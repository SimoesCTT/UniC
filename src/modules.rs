//! Module system: `import "path.uni";`, qualified names
//! (`math::square`, `geometry::Point`, `shapes::Shape::Circle`) and
//! `pub` visibility.
//!
//! The loader reads the entry file and everything it transitively
//! imports, then links them into one program by mangling every
//! top-level name with its module (`math::square` becomes the
//! internal name `math__square`). Diamond imports load a module once;
//! import cycles are an error. Only `pub` items are visible from
//! other modules, and a module may only use qualified names from
//! modules it directly imports. The entry module's `main` keeps its
//! name. After linking, the rest of the compiler sees an ordinary
//! single program, so every back end gets modules for free.

use crate::ast::*;
use crate::checker::is_builtin;
use crate::error::{CompileError, Result};
use crate::parser;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ItemKind {
    Function,
    Struct,
    Enum,
}

impl ItemKind {
    fn describe(self) -> &'static str {
        match self {
            ItemKind::Function => "function",
            ItemKind::Struct => "struct",
            ItemKind::Enum => "enum",
        }
    }
}

#[derive(Clone)]
struct ItemInfo {
    kind: ItemKind,
    public: bool,
    mangled: String,
}

struct Module {
    name: String,
    program: Program,
    imported: Vec<String>,
    is_entry: bool,
}

struct Loader {
    modules: HashMap<String, Module>,
    order: Vec<String>,
    by_path: HashMap<PathBuf, String>,
    stack: Vec<String>,
}

fn module_name_for(path: &Path, is_entry: bool) -> Result<String> {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| {
            CompileError::new(format!("cannot determine module name from {}", path.display()))
        })?;
    let valid = !stem.is_empty()
        && stem
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !stem.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false);
    if !valid {
        return Err(CompileError::new(format!(
            "module file name `{stem}` is not a valid module name (use letters, digits and `_`)"
        )));
    }
    if !is_entry
        && !stem
            .chars()
            .next()
            .map(|c| c.is_ascii_lowercase() || c == '_')
            .unwrap_or(false)
    {
        return Err(CompileError::new(format!(
            "module name `{stem}` must start with a lowercase letter (it is used as `{}::item`)",
            stem.to_lowercase()
        )));
    }
    Ok(stem.to_string())
}

impl Loader {
    fn load(&mut self, path: &Path, is_entry: bool) -> Result<String> {
        let canonical = std::fs::canonicalize(path).map_err(|e| {
            CompileError::new(format!("cannot read module file {}: {e}", path.display()))
        })?;
        if let Some(name) = self.by_path.get(&canonical) {
            if self.stack.contains(name) {
                let mut chain = self.stack.clone();
                chain.push(name.clone());
                return Err(CompileError::new(format!(
                    "import cycle detected: {}",
                    chain.join(" -> ")
                )));
            }
            return Ok(name.clone());
        }
        let name = module_name_for(&canonical, is_entry)?;
        if self.modules.contains_key(&name) {
            return Err(CompileError::new(format!(
                "duplicate module name `{name}` ({} conflicts with an earlier module)",
                canonical.display()
            )));
        }
        let source = std::fs::read_to_string(&canonical).map_err(|e| {
            CompileError::new(format!("cannot read module file {}: {e}", canonical.display()))
        })?;
        let program = parser::parse(&source)
            .map_err(|e| CompileError::new(format!("{}: {e}", canonical.display())))?;
        // Register before recursing so cycles are detected by path.
        self.by_path.insert(canonical.clone(), name.clone());
        self.stack.push(name.clone());
        let parent = canonical.parent().unwrap_or(Path::new(".")).to_path_buf();
        let mut imported = Vec::new();
        let mut result = Ok(());
        for import in &program.imports {
            if import == "std" || import == "std.uni" {
                match self.load_std() {
                    Ok(imported_name) => {
                        if !imported.contains(&imported_name) {
                            imported.push(imported_name);
                        }
                    }
                    Err(e) => {
                        result = Err(e);
                        break;
                    }
                }
                continue;
            }
            let import_path = parent.join(import);
            match self.load(&import_path, false) {
                Ok(imported_name) => {
                    if !imported.contains(&imported_name) {
                        imported.push(imported_name);
                    }
                }
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
        }
        self.stack.pop();
        result?;
        self.modules.insert(
            name.clone(),
            Module { name: name.clone(), program, imported, is_entry },
        );
        self.order.push(name.clone());
        Ok(name)
    }
}

impl Loader {
    fn load_std(&mut self) -> Result<String> {
        if self.modules.contains_key("std") {
            if self.stack.iter().any(|name| name == "std") {
                return Err(CompileError::new("import cycle detected: std -> std"));
            }
            return Ok("std".to_string());
        }
        let program = parser::parse(crate::stdlib::STD_SOURCE)?;
        self.modules.insert(
            "std".to_string(),
            Module {
                name: "std".to_string(),
                program,
                imported: Vec::new(),
                is_entry: false,
            },
        );
        self.order.push("std".to_string());
        Ok("std".to_string())
    }
}

fn build_registry(
    modules: &HashMap<String, Module>,
) -> Result<HashMap<String, HashMap<String, ItemInfo>>> {
    let mut registry = HashMap::new();
    for (module_name, module) in modules {
        let mut items: HashMap<String, ItemInfo> = HashMap::new();
        let mut add = |name: &str, kind: ItemKind, public: bool| -> Result<()> {
            if items.contains_key(name) {
                return Err(CompileError::new(format!(
                    "duplicate item `{name}` in module `{module_name}`"
                )));
            }
            let mangled = if module.is_entry && kind == ItemKind::Function && name == "main" {
                "main".to_string()
            } else {
                format!("{module_name}__{name}")
            };
            items.insert(name.to_string(), ItemInfo { kind, public, mangled });
            Ok(())
        };
        for f in &module.program.functions {
            add(&f.name, ItemKind::Function, f.public)?;
        }
        for st in &module.program.structs {
            add(&st.name, ItemKind::Struct, st.public)?;
        }
        for en in &module.program.enums {
            add(&en.name, ItemKind::Enum, en.public)?;
        }
        registry.insert(module_name.clone(), items);
    }
    Ok(registry)
}

struct Renamer<'a> {
    own_module: &'a str,
    imported: &'a [String],
    registry: &'a HashMap<String, HashMap<String, ItemInfo>>,
    scopes: std::cell::RefCell<Vec<HashSet<String>>>,
}

impl<'a> Renamer<'a> {
    fn is_local(&self, name: &str) -> bool {
        self.scopes.borrow().iter().rev().any(|scope| scope.contains(name))
    }
    fn push_scope(&self, names: impl IntoIterator<Item = String>) {
        self.scopes.borrow_mut().push(names.into_iter().collect());
    }
    fn pop_scope(&self) {
        self.scopes.borrow_mut().pop();
    }
    fn declare(&self, name: &str) {
        if let Some(scope) = self.scopes.borrow_mut().last_mut() {
            scope.insert(name.to_string());
        }
    }
}

impl<'a> Renamer<'a> {
    /// Resolve a possibly-qualified item reference to its mangled
    /// internal name. Unknown *local* names pass through unchanged so
    /// the type checker can report them in context; unknown or
    /// private *qualified* names are errors here.
    fn resolve(&self, name: &str, expected: ItemKind) -> Result<String> {
        match name.split_once("::") {
            None => {
                if let Some(item) = self
                    .registry
                    .get(self.own_module)
                    .and_then(|items| items.get(name))
                {
                    if item.kind != expected {
                        return Err(CompileError::new(format!(
                            "`{name}` is a {}, not a {}",
                            item.kind.describe(),
                            expected.describe()
                        )));
                    }
                    Ok(item.mangled.clone())
                } else {
                    Ok(name.to_string())
                }
            }
            Some((module, item_name)) => {
                if module != self.own_module && !self.imported.iter().any(|m| m == module) {
                    return Err(CompileError::new(format!(
                        "module `{module}` is not imported by `{}` (add `import \"{module}.uni\";`)",
                        self.own_module
                    )));
                }
                let item = self
                    .registry
                    .get(module)
                    .and_then(|items| items.get(item_name))
                    .ok_or_else(|| {
                        CompileError::new(format!(
                            "module `{module}` has no item `{item_name}`"
                        ))
                    })?;
                if module != self.own_module && !item.public {
                    return Err(CompileError::new(format!(
                        "`{module}::{item_name}` is private (declare it `pub` in {module}.uni)"
                    )));
                }
                if item.kind != expected {
                    return Err(CompileError::new(format!(
                        "`{module}::{item_name}` is a {}, not a {}",
                        item.kind.describe(),
                        expected.describe()
                    )));
                }
                Ok(item.mangled.clone())
            }
        }
    }

    fn resolve_type(&self, ty: &mut Type) -> Result<()> {
        match ty {
            Type::Struct(name, args) => {
                // A type name may be a struct or an enum; try both.
                // Type parameters are not in the registry and pass
                // through resolve() unchanged as local names.
                let resolved = match self.resolve(name, ItemKind::Struct) {
                    Ok(resolved) => resolved,
                    Err(_) => self.resolve(name, ItemKind::Enum)?,
                };
                *name = resolved;
                for arg in args.iter_mut() {
                    self.resolve_type(arg)?;
                }
                Ok(())
            }
            Type::Enum(name, args) => {
                *name = self.resolve(name, ItemKind::Enum)?;
                for arg in args.iter_mut() {
                    self.resolve_type(arg)?;
                }
                Ok(())
            }
            Type::Array(elem) => self.resolve_type(elem),
            Type::Func(params, ret) => {
                for param in params.iter_mut() {
                    self.resolve_type(param)?;
                }
                self.resolve_type(ret)
            }
            _ => Ok(()),
        }
    }

    fn resolve_pattern(&self, pattern: &mut Pattern) -> Result<()> {
        if let Pattern::Variant { enum_name, .. } = pattern {
            *enum_name = self.resolve(enum_name, ItemKind::Enum)?;
        }
        Ok(())
    }

    fn expr(&self, expr: &mut Expr) -> Result<()> {
        match expr {
            Expr::Call { name, type_args, args } => {
                if !is_builtin(name) && !self.is_local(name) {
                    *name = self.resolve(name, ItemKind::Function)?;
                }
                for ty in type_args.iter_mut() {
                    self.resolve_type(ty)?;
                }
                for arg in args.iter_mut() {
                    self.expr(arg)?;
                }
            }
            Expr::CallExpr { callee, args } => {
                self.expr(callee)?;
                for arg in args.iter_mut() {
                    self.expr(arg)?;
                }
            }
            Expr::Lambda { params, return_type, body } => {
                for (_, ty) in params.iter_mut() {
                    self.resolve_type(ty)?;
                }
                self.resolve_type(return_type)?;
                self.push_scope(params.iter().map(|(n, _)| n.clone()));
                let result = self.stmts(body);
                self.pop_scope();
                result?;
            }
            Expr::Var(name) => {
                if name.contains("::") {
                    *name = self.resolve(name, ItemKind::Function)?;
                } else if !self.is_local(name) {
                    // Function referenced as a value.
                    if let Some(item) = self
                        .registry
                        .get(self.own_module)
                        .and_then(|items| items.get(name.as_str()))
                    {
                        if item.kind == ItemKind::Function {
                            *name = item.mangled.clone();
                        }
                    }
                }
            }
            Expr::StructLit { name, type_args, fields } => {
                *name = self.resolve(name, ItemKind::Struct)?;
                for ty in type_args.iter_mut() {
                    self.resolve_type(ty)?;
                }
                for (_, value) in fields.iter_mut() {
                    self.expr(value)?;
                }
            }
            Expr::EnumLit { enum_name, type_args, args, .. } => {
                *enum_name = self.resolve(enum_name, ItemKind::Enum)?;
                for ty in type_args.iter_mut() {
                    self.resolve_type(ty)?;
                }
                for arg in args.iter_mut() {
                    self.expr(arg)?;
                }
            }
            Expr::Match { scrutinee, arms } => {
                self.expr(scrutinee)?;
                for arm in arms.iter_mut() {
                    self.resolve_pattern(&mut arm.pattern)?;
                    let bindings = match &arm.pattern {
                        Pattern::Variant { bindings, .. } => bindings.clone(),
                        Pattern::Wildcard => Vec::new(),
                    };
                    self.push_scope(bindings);
                    let result = self.expr(&mut arm.expr);
                    self.pop_scope();
                    result?;
                }
            }
            Expr::ArrayLit { elems, elem_type } => {
                if let Some(ty) = elem_type {
                    self.resolve_type(ty)?;
                }
                for elem in elems.iter_mut() {
                    self.expr(elem)?;
                }
            }
            Expr::Index { target, index } => {
                self.expr(target)?;
                self.expr(index)?;
            }
            Expr::Field { target, .. } => self.expr(target)?,
            Expr::Unary { expr, .. } => self.expr(expr)?,
            Expr::Binary { left, right, .. } => {
                self.expr(left)?;
                self.expr(right)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn stmt(&self, stmt: &mut Stmt) -> Result<()> {
        match stmt {
            Stmt::Let { name, ty, init, .. } => {
                if let Some(ty) = ty {
                    self.resolve_type(ty)?;
                }
                self.expr(init)?;
                self.declare(name);
            }
            Stmt::Assign { expr, .. } => self.expr(expr)?,
            Stmt::IndexAssign { target, index, expr } => {
                self.expr(target)?;
                self.expr(index)?;
                self.expr(expr)?;
            }
            Stmt::FieldAssign { target, expr, .. } => {
                self.expr(target)?;
                self.expr(expr)?;
            }
            Stmt::Print(expr) | Stmt::Expr(expr) => self.expr(expr)?,
            Stmt::Return(Some(expr)) => self.expr(expr)?,
            Stmt::Return(None) | Stmt::Break | Stmt::Continue => {}
            Stmt::If { cond, then_block, else_block } => {
                self.expr(cond)?;
                self.push_scope([]);
                let result = self.stmts(then_block);
                self.pop_scope();
                result?;
                if let Some(else_block) = else_block {
                    self.push_scope([]);
                    let result = self.stmts(else_block);
                    self.pop_scope();
                    result?;
                }
            }
            Stmt::While { cond, body } => {
                self.expr(cond)?;
                self.push_scope([]);
                let result = self.stmts(body);
                self.pop_scope();
                result?;
            }
            Stmt::For { var, start, end, body } => {
                self.expr(start)?;
                self.expr(end)?;
                self.push_scope([var.clone()]);
                let result = self.stmts(body);
                self.pop_scope();
                result?;
            }
            Stmt::ForEach { var, iterable, body } => {
                self.expr(iterable)?;
                self.push_scope([var.clone()]);
                let result = self.stmts(body);
                self.pop_scope();
                result?;
            }
            Stmt::Match { scrutinee, arms } => {
                self.expr(scrutinee)?;
                for arm in arms.iter_mut() {
                    self.resolve_pattern(&mut arm.pattern)?;
                    let bindings = match &arm.pattern {
                        Pattern::Variant { bindings, .. } => bindings.clone(),
                        Pattern::Wildcard => Vec::new(),
                    };
                    self.push_scope(bindings);
                    let result = self.stmts(&mut arm.body);
                    self.pop_scope();
                    result?;
                }
            }
            Stmt::Block(stmts) => {
                self.push_scope([]);
                let result = self.stmts(stmts);
                self.pop_scope();
                result?;
            }
        }
        Ok(())
    }

    fn stmts(&self, stmts: &mut [Stmt]) -> Result<()> {
        for stmt in stmts.iter_mut() {
            self.stmt(stmt)?;
        }
        Ok(())
    }

    fn program(&self, program: &mut Program) -> Result<()> {
        for st in program.structs.iter_mut() {
            for (_, ty) in st.fields.iter_mut() {
                self.resolve_type(ty)?;
            }
            st.name = self.resolve(&st.name.clone(), ItemKind::Struct)?;
        }
        for en in program.enums.iter_mut() {
            for variant in en.variants.iter_mut() {
                for ty in variant.fields.iter_mut() {
                    self.resolve_type(ty)?;
                }
            }
            en.name = self.resolve(&en.name.clone(), ItemKind::Enum)?;
        }
        for f in program.functions.iter_mut() {
            for (_, ty) in f.params.iter_mut() {
                self.resolve_type(ty)?;
            }
            self.resolve_type(&mut f.return_type)?;
            self.push_scope(f.params.iter().map(|(n, _)| n.clone()));
            let result = self.stmts(&mut f.body);
            self.pop_scope();
            result?;
            f.name = self.resolve(&f.name.clone(), ItemKind::Function)?;
        }
        program.imports.clear();
        Ok(())
    }
}

/// Load an entry file and everything it imports, linked into one
/// program ready for type checking.
pub fn load_program(entry_path: &Path) -> Result<Program> {
    let mut loader = Loader {
        modules: HashMap::new(),
        order: Vec::new(),
        by_path: HashMap::new(),
        stack: Vec::new(),
    };
    let entry_name = loader.load(entry_path, true)?;
    let entry = loader.modules.get(&entry_name).expect("entry module");
    if !entry.program.functions.iter().any(|f| f.name == "main") {
        return Err(CompileError::new(format!(
            "entry module `{entry_name}` has no `main` function"
        )));
    }
    let registry = build_registry(&loader.modules)?;
    let mut merged = Program {
        functions: Vec::new(),
        structs: Vec::new(),
        enums: Vec::new(),
        imports: Vec::new(),
    };
    let mut seen_modules = HashSet::new();
    for module_name in &loader.order {
        if !seen_modules.insert(module_name.clone()) {
            continue;
        }
        let module = loader.modules.get_mut(module_name).expect("module");
        let own = module.name.clone();
        let imported = module.imported.clone();
        let renamer = Renamer { own_module: &own, imported: &imported, registry: &registry, scopes: std::cell::RefCell::new(Vec::new()) };
        renamer.program(&mut module.program).map_err(|e| {
            CompileError::new(format!("in module `{module_name}`: {e}"))
        })?;
        merged.functions.append(&mut module.program.functions);
        merged.structs.append(&mut module.program.structs);
        merged.enums.append(&mut module.program.enums);
    }
    Ok(merged)
}
