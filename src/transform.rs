//! Lowering passes that run after module linking and before type
//! checking:
//!
//! 1. **Monomorphization** of generics. Generic functions, structs
//!    and enums are templates; every concrete use instantiates a
//!    specialized copy (`Pair<int, string>` becomes `Pair__int__string`),
//!    with type arguments inferred from arguments, field/payload
//!    values, or the expected type. Unused templates are dropped.
//! 2. **Defunctionalization** of closures. Each distinct function
//!    type `fn(A) -> B` becomes a generated enum whose variants are
//!    the lambda sites and named functions of that type, carrying
//!    their captured variables in a generated environment struct.
//!    Indirect calls become calls to a generated dispatch function
//!    that matches on the variant.
//!
//! After both passes the program contains only the core language the
//! checker and the seven back ends already implement, so generics
//! and closures work identically on every target.

use crate::ast::*;
use crate::checker::{builtin_signature, is_builtin};
use crate::error::{CompileError, Result};
use std::collections::{HashMap, HashSet};

pub fn lower(program: Program) -> Result<Program> {
    validate_definitions(&program)?;
    validate_assignments(&program)?;
    let program = monomorphize(program)?;
    defunctionalize(program)
}

/// Checks that must run on the program as written, before
/// monomorphization drops unused generic templates (and before
/// the checker, which only sees the lowered program):
/// redefining a builtin name and duplicate type parameters are
/// errors even in a generic definition that is never instantiated,
/// and so are the instantiation-independent errors validated by
/// `validate_generic_templates` below.
/// (Module-qualified definitions such as `math::len` are caught
/// earlier, in `compile_file`, before linking renames them.)
fn validate_definitions(program: &Program) -> Result<()> {
    fn check_type_params(kind: &str, name: &str, type_params: &[String]) -> Result<()> {
        let mut seen = HashSet::new();
        for param in type_params {
            if !seen.insert(param.clone()) {
                return Err(CompileError::new(format!(
                    "duplicate type parameter `{param}` in {kind} `{name}`"
                )));
            }
        }
        Ok(())
    }
    for st in &program.structs {
        check_type_params("struct", &st.name, &st.type_params)?;
    }
    for en in &program.enums {
        check_type_params("enum", &en.name, &en.type_params)?;
    }
    for f in &program.functions {
        check_type_params("function", &f.name, &f.type_params)?;
        if is_builtin(&f.name) {
            return Err(CompileError::new(format!(
                "`{}` is a built-in function and cannot be redefined",
                f.name
            )));
        }
    }
    validate_generic_templates(program)
}

/// Validate generic templates for the errors that do not depend on
/// the type arguments they are eventually instantiated with, so a
/// template that is never used (and is therefore dropped by
/// monomorphization before the checker runs) is still checked for:
/// unknown type names and wrong numbers of type arguments in type
/// positions, duplicate fields/variants/parameters, `void` fields
/// and payloads, undefined variables and assignment targets,
/// undefined functions and wrong argument counts, struct literals
/// with unknown/missing/duplicate fields, enum literals and match
/// patterns naming unknown enums/variants or the wrong number of
/// payload values/bindings, and `break`/`continue` outside a loop.
///
/// What is deliberately NOT checked here is anything that depends
/// on the concrete type arguments: whether `x + 1` or `x.field`
/// type-checks for a parameter `x: T` can only be decided at
/// instantiation time, and a template that is valid for some type
/// arguments (say `fn id<T>(x: T) -> string { return x; }` at
/// `T = string`) must not be rejected because it would fail at
/// others. Those errors are still reported when the template is
/// instantiated, exactly as before.
fn validate_generic_templates(program: &Program) -> Result<()> {
    let validator = GenericValidator {
        structs: program.structs.iter().map(|s| (s.name.as_str(), s)).collect(),
        enums: program.enums.iter().map(|e| (e.name.as_str(), e)).collect(),
        functions: program
            .functions
            .iter()
            .map(|f| (f.name.as_str(), f))
            .collect(),
    };
    for st in &program.structs {
        if st.type_params.is_empty() {
            continue;
        }
        let context = format!("generic struct `{}`", st.name);
        let mut seen = HashSet::new();
        for (field, ty) in &st.fields {
            if !seen.insert(field.clone()) {
                return Err(CompileError::new(format!(
                    "duplicate field `{field}` in {context}"
                )));
            }
            if *ty == Type::Void {
                return Err(CompileError::new(format!(
                    "field `{field}` of {context} cannot have type void"
                )));
            }
            validator.type_ref(ty, &st.type_params, &context)?;
        }
    }
    for en in &program.enums {
        if en.type_params.is_empty() {
            continue;
        }
        let context = format!("generic enum `{}`", en.name);
        let mut seen = HashSet::new();
        for variant in &en.variants {
            if !seen.insert(variant.name.clone()) {
                return Err(CompileError::new(format!(
                    "duplicate variant `{}` in {context}",
                    variant.name
                )));
            }
            for ty in &variant.fields {
                if *ty == Type::Void {
                    return Err(CompileError::new(format!(
                        "variant `{}::{}` in {context} cannot have a void payload",
                        en.name, variant.name
                    )));
                }
                validator.type_ref(ty, &en.type_params, &context)?;
            }
        }
    }
    for f in &program.functions {
        if f.type_params.is_empty() {
            continue;
        }
        let context = format!("generic function `{}`", f.name);
        let mut seen = HashSet::new();
        for (pname, pty) in &f.params {
            if !seen.insert(pname.clone()) {
                return Err(CompileError::new(format!(
                    "duplicate parameter `{pname}` in {context}"
                )));
            }
            validator.type_ref(pty, &f.type_params, &context)?;
        }
        validator.type_ref(&f.return_type, &f.type_params, &context)?;
        let mut scopes: Vec<HashSet<String>> = vec![f.params.iter().map(|(n, _)| n.clone()).collect()];
        validator.stmts(&f.body, &mut scopes, &f.type_params, &context, 0)?;
    }
    Ok(())
}

struct GenericValidator<'a> {
    structs: HashMap<&'a str, &'a StructDef>,
    enums: HashMap<&'a str, &'a EnumDef>,
    functions: HashMap<&'a str, &'a Function>,
}

impl GenericValidator<'_> {
    /// A type as written inside a generic definition: every named
    /// type must be one of the definition's type parameters or a
    /// defined struct/enum used with exactly as many type
    /// arguments as it declares.
    fn type_ref(&self, ty: &Type, type_params: &[String], context: &str) -> Result<()> {
        match ty {
            Type::Array(elem) => {
                if **elem == Type::Void {
                    return Err(CompileError::new(format!(
                        "{context}: array element type cannot be void"
                    )));
                }
                self.type_ref(elem, type_params, context)
            }
            Type::Struct(name, args) | Type::Enum(name, args) => {
                if type_params.iter().any(|p| p == name) {
                    if !args.is_empty() {
                        return Err(CompileError::new(format!(
                            "{context}: type parameter `{name}` takes no type arguments"
                        )));
                    }
                    return Ok(());
                }
                let declared = if let Some(def) = self.structs.get(name.as_str()) {
                    Some(("struct", def.type_params.len()))
                } else if let Some(def) = self.enums.get(name.as_str()) {
                    Some(("enum", def.type_params.len()))
                } else {
                    None
                };
                let (kind, expected) = declared.ok_or_else(|| {
                    CompileError::new(format!("{context}: unknown type `{name}`"))
                })?;
                if args.len() != expected {
                    return Err(CompileError::new(format!(
                        "{context}: {kind} `{name}` takes {expected} type argument(s), got {}",
                        args.len()
                    )));
                }
                for arg in args {
                    self.type_ref(arg, type_params, context)?;
                }
                Ok(())
            }
            Type::Generic(name) => {
                if type_params.iter().any(|p| p == name) {
                    Ok(())
                } else {
                    Err(CompileError::new(format!(
                        "{context}: unknown type `{name}`"
                    )))
                }
            }
            Type::Func(params, ret) => {
                for param in params {
                    self.type_ref(param, type_params, context)?;
                }
                self.type_ref(ret, type_params, context)
            }
            _ => Ok(()),
        }
    }

    fn type_args(
        &self,
        args: &[Type],
        type_params: &[String],
        context: &str,
    ) -> Result<()> {
        for arg in args {
            self.type_ref(arg, type_params, context)?;
        }
        Ok(())
    }

    fn in_scope(scopes: &[HashSet<String>], name: &str) -> bool {
        scopes.iter().rev().any(|scope| scope.contains(name))
    }

    fn block(
        &self,
        stmts: &[Stmt],
        scopes: &mut Vec<HashSet<String>>,
        type_params: &[String],
        context: &str,
        loop_depth: usize,
    ) -> Result<()> {
        scopes.push(HashSet::new());
        let result = self.stmts(stmts, scopes, type_params, context, loop_depth);
        scopes.pop();
        result
    }

    fn stmts(
        &self,
        stmts: &[Stmt],
        scopes: &mut Vec<HashSet<String>>,
        type_params: &[String],
        context: &str,
        loop_depth: usize,
    ) -> Result<()> {
        for stmt in stmts {
            self.stmt(stmt, scopes, type_params, context, loop_depth)?;
        }
        Ok(())
    }

    fn stmt(
        &self,
        stmt: &Stmt,
        scopes: &mut Vec<HashSet<String>>,
        type_params: &[String],
        context: &str,
        loop_depth: usize,
    ) -> Result<()> {
        match stmt {
            Stmt::Let { name, ty, init, .. } => {
                if let Some(ty) = ty {
                    self.type_ref(ty, type_params, context)?;
                }
                self.expr(init, scopes, type_params, context)?;
                scopes
                    .last_mut()
                    .expect("scope")
                    .insert(name.clone());
                Ok(())
            }
            Stmt::Assign { name, expr } => {
                self.expr(expr, scopes, type_params, context)?;
                if Self::in_scope(scopes, name) {
                    Ok(())
                } else {
                    Err(CompileError::new(format!(
                        "assignment to undefined variable `{name}` in {context}"
                    )))
                }
            }
            Stmt::IndexAssign { target, index, expr } => {
                self.expr(target, scopes, type_params, context)?;
                self.expr(index, scopes, type_params, context)?;
                self.expr(expr, scopes, type_params, context)
            }
            Stmt::FieldAssign { target, expr, .. } => {
                self.expr(target, scopes, type_params, context)?;
                self.expr(expr, scopes, type_params, context)
            }
            Stmt::Print(expr) | Stmt::Expr(expr) | Stmt::Return(Some(expr)) => {
                self.expr(expr, scopes, type_params, context)
            }
            Stmt::Return(None) => Ok(()),
            Stmt::Break | Stmt::Continue => {
                if loop_depth == 0 {
                    let keyword = if matches!(stmt, Stmt::Break) {
                        "break"
                    } else {
                        "continue"
                    };
                    Err(CompileError::new(format!(
                        "`{keyword}` outside of a loop in {context}"
                    )))
                } else {
                    Ok(())
                }
            }
            Stmt::If { cond, then_block, else_block } => {
                self.expr(cond, scopes, type_params, context)?;
                self.block(then_block, scopes, type_params, context, loop_depth)?;
                if let Some(else_block) = else_block {
                    self.block(else_block, scopes, type_params, context, loop_depth)?;
                }
                Ok(())
            }
            Stmt::While { cond, body } => {
                self.expr(cond, scopes, type_params, context)?;
                self.block(body, scopes, type_params, context, loop_depth + 1)
            }
            Stmt::For { var, start, end, body } => {
                self.expr(start, scopes, type_params, context)?;
                self.expr(end, scopes, type_params, context)?;
                scopes.push(HashSet::from([var.clone()]));
                let result = self.stmts(body, scopes, type_params, context, loop_depth + 1);
                scopes.pop();
                result
            }
            Stmt::ForEach { var, iterable, body } => {
                self.expr(iterable, scopes, type_params, context)?;
                scopes.push(HashSet::from([var.clone()]));
                let result = self.stmts(body, scopes, type_params, context, loop_depth + 1);
                scopes.pop();
                result
            }
            Stmt::Match { scrutinee, arms } => {
                self.expr(scrutinee, scopes, type_params, context)?;
                for arm in arms {
                    let bindings = self.pattern(&arm.pattern, context)?;
                    scopes.push(bindings);
                    let result =
                        self.stmts(&arm.body, scopes, type_params, context, loop_depth);
                    scopes.pop();
                    result?;
                }
                Ok(())
            }
            Stmt::Block(inner) => self.block(inner, scopes, type_params, context, loop_depth),
        }
    }

    /// Validate a match pattern's enum/variant/bindings, returning
    /// the names it binds.
    fn pattern(&self, pattern: &Pattern, context: &str) -> Result<HashSet<String>> {
        match pattern {
            Pattern::Wildcard => Ok(HashSet::new()),
            Pattern::Variant { enum_name, variant, bindings } => {
                let def = self.enums.get(enum_name.as_str()).ok_or_else(|| {
                    CompileError::new(format!(
                        "unknown enum `{enum_name}` in {context}"
                    ))
                })?;
                let variant_def = def.variant(variant).ok_or_else(|| {
                    CompileError::new(format!(
                        "enum `{enum_name}` has no variant `{variant}` in {context}"
                    ))
                })?;
                if bindings.len() != variant_def.fields.len() {
                    return Err(CompileError::new(format!(
                        "pattern `{enum_name}::{variant}` binds {} value(s), \
                         but the variant carries {} in {context}",
                        bindings.len(),
                        variant_def.fields.len()
                    )));
                }
                let mut bound = HashSet::new();
                for binding in bindings {
                    if binding != "_" && !bound.insert(binding.clone()) {
                        return Err(CompileError::new(format!(
                            "duplicate binding `{binding}` in pattern \
                             `{enum_name}::{variant}` in {context}"
                        )));
                    }
                }
                Ok(bound)
            }
        }
    }

    fn expr(
        &self,
        expr: &Expr,
        scopes: &mut Vec<HashSet<String>>,
        type_params: &[String],
        context: &str,
    ) -> Result<()> {
        match expr {
            Expr::Int(_) | Expr::Float(_) | Expr::Bool(_) | Expr::Str(_) => Ok(()),
            Expr::Var(name) => {
                // A variable in scope, or a named function used as
                // a value (plain or generic; monomorphization
                // instantiates the latter from the expected type).
                if Self::in_scope(scopes, name) || self.functions.contains_key(name.as_str()) {
                    Ok(())
                } else {
                    Err(CompileError::new(format!(
                        "undefined variable `{name}` in {context}"
                    )))
                }
            }
            Expr::Unary { expr: inner, .. } => self.expr(inner, scopes, type_params, context),
            Expr::Binary { left, right, .. } => {
                self.expr(left, scopes, type_params, context)?;
                self.expr(right, scopes, type_params, context)
            }
            Expr::Call { name, type_args, args } => {
                self.type_args(type_args, type_params, context)?;
                for arg in args {
                    self.expr(arg, scopes, type_params, context)?;
                }
                // A call through a closure variable: its arity
                // depends on the variable's type, which may itself
                // involve a type parameter, so it is not checked
                // here.
                if Self::in_scope(scopes, name) {
                    return Ok(());
                }
                if is_builtin(name) {
                    if !type_args.is_empty() {
                        return Err(CompileError::new(format!(
                            "`{name}` is a built-in function and does not take \
                             type arguments in {context}"
                        )));
                    }
                    let expected = match name.as_str() {
                        "push" => 2,
                        "substr" => 3,
                        "char_at" | "char_code" | "pow" | "write_file" => 2,
                        "args" | "read_line" => 0,
                        _ => builtin_signature(name).map(|(p, _)| p.len()).unwrap_or(1),
                    };
                    if args.len() != expected {
                        return Err(CompileError::new(format!(
                            "`{name}` takes {expected} argument(s), got {} in {context}",
                            args.len()
                        )));
                    }
                    return Ok(());
                }
                let def = self.functions.get(name.as_str()).ok_or_else(|| {
                    CompileError::new(format!(
                        "undefined function `{name}` in {context}"
                    ))
                })?;
                if !type_args.is_empty() && type_args.len() != def.type_params.len() {
                    return Err(CompileError::new(format!(
                        "function `{name}` takes {} type argument(s), got {} in {context}",
                        def.type_params.len(),
                        type_args.len()
                    )));
                }
                if args.len() != def.params.len() {
                    return Err(CompileError::new(format!(
                        "function `{name}` takes {} argument(s), got {} in {context}",
                        def.params.len(),
                        args.len()
                    )));
                }
                Ok(())
            }
            Expr::CallExpr { callee, args } => {
                self.expr(callee, scopes, type_params, context)?;
                for arg in args {
                    self.expr(arg, scopes, type_params, context)?;
                }
                Ok(())
            }
            Expr::Lambda { params, return_type, body } => {
                let mut seen = HashSet::new();
                for (pname, pty) in params {
                    if !seen.insert(pname.clone()) {
                        return Err(CompileError::new(format!(
                            "duplicate parameter `{pname}` in closure in {context}"
                        )));
                    }
                    self.type_ref(pty, type_params, context)?;
                }
                self.type_ref(return_type, type_params, context)?;
                scopes.push(params.iter().map(|(n, _)| n.clone()).collect());
                // A closure is its own function: `break` inside it
                // is not inside any enclosing loop.
                let result = self.stmts(body, scopes, type_params, context, 0);
                scopes.pop();
                result
            }
            Expr::ArrayLit { elems, .. } => {
                for elem in elems {
                    self.expr(elem, scopes, type_params, context)?;
                }
                Ok(())
            }
            Expr::Index { target, index } => {
                self.expr(target, scopes, type_params, context)?;
                self.expr(index, scopes, type_params, context)
            }
            Expr::Field { target, .. } => self.expr(target, scopes, type_params, context),
            Expr::StructLit { name, type_args, fields } => {
                self.type_args(type_args, type_params, context)?;
                for (_, value) in fields {
                    self.expr(value, scopes, type_params, context)?;
                }
                let def = self.structs.get(name.as_str()).ok_or_else(|| {
                    CompileError::new(format!("unknown struct `{name}` in {context}"))
                })?;
                if !type_args.is_empty() && type_args.len() != def.type_params.len() {
                    return Err(CompileError::new(format!(
                        "struct `{name}` takes {} type argument(s), got {} in {context}",
                        def.type_params.len(),
                        type_args.len()
                    )));
                }
                let mut seen = HashSet::new();
                for (field, _) in fields {
                    if !seen.insert(field.clone()) {
                        return Err(CompileError::new(format!(
                            "duplicate field `{field}` in `{name}` literal in {context}"
                        )));
                    }
                    if def.field_type(field).is_none() {
                        return Err(CompileError::new(format!(
                            "struct `{name}` has no field `{field}` in {context}"
                        )));
                    }
                }
                for (field, _) in &def.fields {
                    if !seen.contains(field) {
                        return Err(CompileError::new(format!(
                            "missing field `{field}` in `{name}` literal in {context}"
                        )));
                    }
                }
                Ok(())
            }
            Expr::EnumLit { enum_name, type_args, variant, args } => {
                self.type_args(type_args, type_params, context)?;
                for arg in args {
                    self.expr(arg, scopes, type_params, context)?;
                }
                let def = self.enums.get(enum_name.as_str()).ok_or_else(|| {
                    CompileError::new(format!(
                        "unknown enum `{enum_name}` in {context}"
                    ))
                })?;
                if !type_args.is_empty() && type_args.len() != def.type_params.len() {
                    return Err(CompileError::new(format!(
                        "enum `{enum_name}` takes {} type argument(s), got {} in {context}",
                        def.type_params.len(),
                        type_args.len()
                    )));
                }
                let variant_def = def.variant(variant).ok_or_else(|| {
                    CompileError::new(format!(
                        "enum `{enum_name}` has no variant `{variant}` in {context}"
                    ))
                })?;
                if args.len() != variant_def.fields.len() {
                    return Err(CompileError::new(format!(
                        "`{enum_name}::{variant}` takes {} argument(s), got {} in {context}",
                        variant_def.fields.len(),
                        args.len()
                    )));
                }
                Ok(())
            }
            Expr::Match { scrutinee, arms } => {
                self.expr(scrutinee, scopes, type_params, context)?;
                for arm in arms {
                    let bindings = self.pattern(&arm.pattern, context)?;
                    scopes.push(bindings);
                    let result = self.expr(&arm.expr, scopes, type_params, context);
                    scopes.pop();
                    result?;
                }
                Ok(())
            }
        }
    }
}

/// Reject assignment to an immutable variable, including one
/// captured by a closure.
///
/// The checker enforces this for locals, parameters, loop
/// variables and match bindings, but by the time it runs,
/// defunctionalization has turned a captured variable into a
/// field of a generated environment struct, and field assignment
/// is always allowed -- so `let x = 1; let f = fn() -> int {
/// x = 2; return x; };` used to compile. This pass runs while
/// scopes and `let mut` are still visible. Assignment to a
/// `let mut` capture stays allowed (and persists across calls
/// through the environment struct). Field/index assignment
/// through an immutable binding (`p.x = ...`, `a[i] = ...`) is
/// reference mutation, not rebinding, and stays allowed.
fn validate_assignments(program: &Program) -> Result<()> {
    // Scope stack: name -> (mutable, lambda depth at declaration).
    type Scopes = Vec<HashMap<String, (bool, usize)>>;
    fn lookup(scopes: &Scopes, name: &str) -> Option<(bool, usize)> {
        scopes.iter().rev().find_map(|scope| scope.get(name).copied())
    }
    fn declare(scopes: &mut Scopes, name: &str, mutable: bool, depth: usize) {
        scopes
            .last_mut()
            .expect("scope")
            .insert(name.to_string(), (mutable, depth));
    }
    fn block(stmts: &[Stmt], scopes: &mut Scopes, depth: usize) -> Result<()> {
        scopes.push(HashMap::new());
        let result = stmts_all(stmts, scopes, depth);
        scopes.pop();
        result
    }
    fn stmts_all(stmts: &[Stmt], scopes: &mut Scopes, depth: usize) -> Result<()> {
        for stmt in stmts {
            stmt_all(stmt, scopes, depth)?;
        }
        Ok(())
    }
    fn stmt_all(stmt: &Stmt, scopes: &mut Scopes, depth: usize) -> Result<()> {
        match stmt {
            Stmt::Let { name, mutable, init, .. } => {
                expr_all(init, scopes, depth)?;
                declare(scopes, name, *mutable, depth);
            }
            Stmt::Assign { name, expr: value } => {
                expr_all(value, scopes, depth)?;
                if let Some((mutable, declared_depth)) = lookup(scopes, name) {
                    if !mutable {
                        return Err(CompileError::new(if declared_depth < depth {
                            format!(
                                "cannot assign to immutable captured variable `{name}` \
                                 (declare it with `let mut`)"
                            )
                        } else {
                            format!(
                                "cannot assign to immutable variable `{name}` \
                                 (declare it with `let mut`)"
                            )
                        }));
                    }
                }
                // Unknown names are left for the checker to report.
            }
            Stmt::IndexAssign { target, index, expr: value } => {
                expr_all(target, scopes, depth)?;
                expr_all(index, scopes, depth)?;
                expr_all(value, scopes, depth)?;
            }
            Stmt::FieldAssign { target, expr: value, .. } => {
                expr_all(target, scopes, depth)?;
                expr_all(value, scopes, depth)?;
            }
            Stmt::Print(expr) | Stmt::Expr(expr) | Stmt::Return(Some(expr)) => {
                expr_all(expr, scopes, depth)?;
            }
            Stmt::Return(None) | Stmt::Break | Stmt::Continue => {}
            Stmt::If { cond, then_block, else_block } => {
                expr_all(cond, scopes, depth)?;
                block(then_block, scopes, depth)?;
                if let Some(else_block) = else_block {
                    block(else_block, scopes, depth)?;
                }
            }
            Stmt::While { cond, body } => {
                expr_all(cond, scopes, depth)?;
                block(body, scopes, depth)?;
            }
            Stmt::For { var, start, end, body } => {
                expr_all(start, scopes, depth)?;
                expr_all(end, scopes, depth)?;
                scopes.push(HashMap::new());
                declare(scopes, var, false, depth);
                let result = stmts_all(body, scopes, depth);
                scopes.pop();
                result?;
            }
            Stmt::ForEach { var, iterable, body } => {
                expr_all(iterable, scopes, depth)?;
                scopes.push(HashMap::new());
                declare(scopes, var, false, depth);
                let result = stmts_all(body, scopes, depth);
                scopes.pop();
                result?;
            }
            Stmt::Match { scrutinee, arms } => {
                expr_all(scrutinee, scopes, depth)?;
                for arm in arms {
                    scopes.push(HashMap::new());
                    if let Pattern::Variant { bindings, .. } = &arm.pattern {
                        for binding in bindings {
                            if binding != "_" {
                                declare(scopes, binding, false, depth);
                            }
                        }
                    }
                    let result = stmts_all(&arm.body, scopes, depth);
                    scopes.pop();
                    result?;
                }
            }
            Stmt::Block(inner) => block(inner, scopes, depth)?,
        }
        Ok(())
    }
    fn expr_all(expr: &Expr, scopes: &mut Scopes, depth: usize) -> Result<()> {
        match expr {
            Expr::Int(_)
            | Expr::Float(_)
            | Expr::Bool(_)
            | Expr::Str(_)
            | Expr::Var(_) => Ok(()),
            Expr::Unary { expr: inner, .. } => expr_all(inner, scopes, depth),
            Expr::Binary { left, right, .. } => {
                expr_all(left, scopes, depth)?;
                expr_all(right, scopes, depth)
            }
            Expr::Call { args, .. } => {
                for arg in args {
                    expr_all(arg, scopes, depth)?;
                }
                Ok(())
            }
            Expr::CallExpr { callee, args } => {
                expr_all(callee, scopes, depth)?;
                for arg in args {
                    expr_all(arg, scopes, depth)?;
                }
                Ok(())
            }
            Expr::Lambda { params, body, .. } => {
                scopes.push(HashMap::new());
                for (name, _) in params {
                    declare(scopes, name, false, depth + 1);
                }
                let result = stmts_all(body, scopes, depth + 1);
                scopes.pop();
                result
            }
            Expr::ArrayLit { elems, .. } => {
                for elem in elems {
                    expr_all(elem, scopes, depth)?;
                }
                Ok(())
            }
            Expr::Index { target, index } => {
                expr_all(target, scopes, depth)?;
                expr_all(index, scopes, depth)
            }
            Expr::Field { target, .. } => expr_all(target, scopes, depth),
            Expr::StructLit { fields, .. } => {
                for (_, value) in fields {
                    expr_all(value, scopes, depth)?;
                }
                Ok(())
            }
            Expr::EnumLit { args, .. } => {
                for arg in args {
                    expr_all(arg, scopes, depth)?;
                }
                Ok(())
            }
            Expr::Match { scrutinee, arms } => {
                expr_all(scrutinee, scopes, depth)?;
                for arm in arms {
                    scopes.push(HashMap::new());
                    if let Pattern::Variant { bindings, .. } = &arm.pattern {
                        for binding in bindings {
                            if binding != "_" {
                                declare(scopes, binding, false, depth);
                            }
                        }
                    }
                    let result = expr_all(&arm.expr, scopes, depth);
                    scopes.pop();
                    result?;
                }
                Ok(())
            }
        }
    }
    for f in &program.functions {
        let mut scopes: Scopes = vec![HashMap::new()];
        for (name, _) in &f.params {
            declare(&mut scopes, name, false, 0);
        }
        stmts_all(&f.body, &mut scopes, 0)?;
    }
    Ok(())
}

fn encode_type(ty: &Type) -> String {
    match ty {
        Type::Int => "int".to_string(),
        Type::Float => "float".to_string(),
        Type::Bool => "bool".to_string(),
        Type::Str => "string".to_string(),
        Type::Void => "void".to_string(),
        Type::Array(elem) => format!("array_{}", encode_type(elem)),
        Type::Struct(name, args) | Type::Enum(name, args) => {
            if args.is_empty() {
                name.clone()
            } else {
                let args: Vec<String> = args.iter().map(encode_type).collect();
                format!("{name}__{}", args.join("__"))
            }
        }
        Type::Generic(name) => name.clone(),
        Type::Func(params, ret) => {
            let params: Vec<String> = params.iter().map(encode_type).collect();
            format!("fn_{}_to_{}", params.join("_"), encode_type(ret))
        }
    }
}

type Subst = HashMap<String, Type>;
type Env = Vec<HashMap<String, Type>>;

fn env_lookup(env: &Env, name: &str) -> Option<Type> {
    env.iter().rev().find_map(|scope| scope.get(name).cloned())
}

// ---------------------------------------------------------------------
// Monomorphization
// ---------------------------------------------------------------------

struct Mono {
    fn_templates: HashMap<String, Function>,
    struct_templates: HashMap<String, StructDef>,
    enum_templates: HashMap<String, EnumDef>,
    concrete: Program,
    struct_defs: HashMap<String, StructDef>,
    enum_defs: HashMap<String, EnumDef>,
    fn_sigs: HashMap<String, (Vec<Type>, Type)>,
    instantiated: HashSet<String>,
    instantiation_args: HashMap<String, (String, Vec<Type>)>,
    instantiations: usize,
    /// Every name the user defined (plain or generic, any kind).
    /// An instantiation whose mangled name lands on one of these
    /// would silently merge with that definition, so it is an
    /// error instead (see `check_mangled`).
    reserved_names: HashSet<String>,
    /// Mangled name -> (kind + template name, type arguments) of
    /// the instantiation that claimed it, so two different
    /// instantiations that encode to the same name are an error
    /// instead of silently sharing one definition.
    mangled_origins: HashMap<String, (String, Vec<Type>)>,
}

/// Caps that keep recursive generic instantiation from exploding.
/// The instantiation-count cap alone is not enough: with
/// `struct Pair<T, U> { ... }` and `fn f<T>(x: T) -> int {
/// return f(Pair { first: x, second: x }); }` each new
/// instantiation's type (and mangled name) is twice the size of
/// the previous one, so memory runs out long before 1,000
/// instantiations. The mangled-name cap catches that doubling
/// (concrete types are represented by their mangled name), while
/// the size/depth caps bound explicit type arguments such as
/// deeply nested function/array types before they are encoded.
const MAX_MANGLED_NAME_LEN: usize = 4096;
const MAX_INSTANTIATED_TYPE_SIZE: usize = 1024;
const MAX_INSTANTIATED_TYPE_DEPTH: usize = 256;

fn monomorphize(program: Program) -> Result<Program> {
    let reserved_names: HashSet<String> = program
        .structs
        .iter()
        .map(|st| st.name.clone())
        .chain(program.enums.iter().map(|en| en.name.clone()))
        .chain(program.functions.iter().map(|f| f.name.clone()))
        .collect();
    let mut mono = Mono {
        fn_templates: HashMap::new(),
        struct_templates: HashMap::new(),
        enum_templates: HashMap::new(),
        concrete: Program {
            functions: Vec::new(),
            structs: Vec::new(),
            enums: Vec::new(),
            imports: Vec::new(),
        },
        struct_defs: HashMap::new(),
        enum_defs: HashMap::new(),
        fn_sigs: HashMap::new(),
        instantiated: HashSet::new(),
        instantiation_args: HashMap::new(),
        instantiations: 0,
        reserved_names,
        mangled_origins: HashMap::new(),
    };
    let mut plain_structs = Vec::new();
    let mut plain_enums = Vec::new();
    let mut plain_fns = Vec::new();
    for st in program.structs {
        if st.type_params.is_empty() {
            mono.struct_defs.insert(st.name.clone(), st.clone());
            plain_structs.push(st);
        } else if mono.struct_templates.insert(st.name.clone(), st).is_some() {
            return Err(CompileError::new("duplicate generic struct definition"));
        }
    }
    for en in program.enums {
        if en.type_params.is_empty() {
            mono.enum_defs.insert(en.name.clone(), en.clone());
            plain_enums.push(en);
        } else if mono.enum_templates.insert(en.name.clone(), en).is_some() {
            return Err(CompileError::new("duplicate generic enum definition"));
        }
    }
    for f in program.functions {
        if f.type_params.is_empty() {
            plain_fns.push(f);
        } else {
            if f.name == "main" {
                return Err(CompileError::new("`main` cannot be generic"));
            }
            if mono.fn_templates.insert(f.name.clone(), f).is_some() {
                return Err(CompileError::new("duplicate generic function definition"));
            }
        }
    }
    // Rewrite plain type definitions first so field types are concrete
    // when function bodies look them up.
    for mut st in plain_structs {
        for (_, ty) in st.fields.iter_mut() {
            *ty = mono.rewrite_type(ty, &Subst::new(), &[])?;
        }
        mono.struct_defs.insert(st.name.clone(), st.clone());
        mono.concrete.structs.push(st);
    }
    for mut en in plain_enums {
        for variant in en.variants.iter_mut() {
            for ty in variant.fields.iter_mut() {
                *ty = mono.rewrite_type(ty, &Subst::new(), &[])?;
            }
        }
        mono.enum_defs.insert(en.name.clone(), en.clone());
        mono.concrete.enums.push(en);
    }
    for f in &plain_fns {
        mono.register_fn_sig(f)?;
    }
    for f in plain_fns {
        let rewritten = mono.rewrite_function(f, &Subst::new(), &[])?;
        mono.concrete.functions.push(rewritten);
    }
    Ok(mono.concrete)
}

impl Mono {
    fn register_fn_sig(&mut self, f: &Function) -> Result<()> {
        let mut params = Vec::new();
        for (_, ty) in &f.params {
            params.push(self.rewrite_type(ty, &Subst::new(), &[])?);
        }
        let ret = self.rewrite_type(&f.return_type, &Subst::new(), &[])?;
        self.fn_sigs.insert(f.name.clone(), (params, ret));
        Ok(())
    }

    fn check_cap(&mut self) -> Result<()> {
        self.instantiations += 1;
        if self.instantiations > 1000 {
            return Err(CompileError::new(
                "too many generic instantiations (recursive generic type?)",
            ));
        }
        Ok(())
    }

    /// Bound the size/depth of explicit instantiation arguments
    /// before they are encoded into a mangled name. Iterative so
    /// the check itself cannot overflow on a deep type.
    fn check_instantiation_size(kind: &str, name: &str, args: &[Type]) -> Result<()> {
        let mut size = 0usize;
        let mut stack: Vec<(&Type, usize)> = args.iter().map(|arg| (arg, 1)).collect();
        while let Some((ty, depth)) = stack.pop() {
            size += 1;
            if size > MAX_INSTANTIATED_TYPE_SIZE || depth > MAX_INSTANTIATED_TYPE_DEPTH {
                return Err(CompileError::new(format!(
                    "generic instantiation of {kind} `{name}` is too large \
                     (recursive generic type?)"
                )));
            }
            match ty {
                Type::Array(elem) => stack.push((elem, depth + 1)),
                Type::Struct(_, inner) | Type::Enum(_, inner) => {
                    for arg in inner {
                        stack.push((arg, depth + 1));
                    }
                }
                Type::Func(params, ret) => {
                    for param in params {
                        stack.push((param, depth + 1));
                    }
                    stack.push((ret, depth + 1));
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Validate a mangled instantiation name: size cap, collision
    /// with a user definition, and collision with a different
    /// instantiation that happens to encode the same way (e.g.
    /// `Pair<int[]>` vs `Pair<array_int>`). Returns true when this
    /// exact instantiation was already claimed.
    ///
    /// This does not make mangling injective -- a user definition
    /// named e.g. `Pair__int__string` still cannot coexist with
    /// `Pair<int, string>` -- but it turns what used to be a
    /// confusing duplicate-definition error (or, for two
    /// instantiations, silently sharing one definition) into a
    /// clear error. A fully injective encoding would have to
    /// rename every user definition containing `_`, changing the
    /// names in generated code on every target.
    fn check_mangled(
        &mut self,
        kind: &str,
        name: &str,
        args: &[Type],
        mangled: &str,
    ) -> Result<bool> {
        if mangled.len() > MAX_MANGLED_NAME_LEN {
            return Err(CompileError::new(format!(
                "generic instantiation of {kind} `{name}` is too large \
                 (recursive generic type?)"
            )));
        }
        if self.reserved_names.contains(mangled) {
            return Err(CompileError::new(format!(
                "generic instantiation `{mangled}` collides with the existing \
                 definition `{mangled}`; rename that definition"
            )));
        }
        let origin = (format!("{kind} {name}"), args.to_vec());
        match self.mangled_origins.get(mangled) {
            Some(existing) if *existing == origin => Ok(true),
            Some((existing_kind, _)) => Err(CompileError::new(format!(
                "generic instantiation `{mangled}` collides with an instantiation \
                 of {existing_kind} that encodes to the same name; rename one of them"
            ))),
            None => {
                self.mangled_origins.insert(mangled.to_string(), origin);
                Ok(false)
            }
        }
    }

    /// Record type-parameter bindings from an expected type, when
    /// it names this template directly (`Option<int>`, as produced
    /// by substituting into a parameter/field/payload type) or is
    /// one of its instantiations (the mangled `Option__int`).
    #[allow(clippy::too_many_arguments)]
    fn bindings_from_expected(
        &mut self,
        template_name: &str,
        template_params: &[String],
        expected: Option<&Type>,
        subst: &Subst,
        type_params: &[String],
        bindings: &mut Subst,
    ) -> Result<()> {
        let (expected_name, expected_args) = match expected {
            Some(Type::Struct(name, args)) | Some(Type::Enum(name, args)) => (name, args),
            _ => return Ok(()),
        };
        if expected_name == template_name
            && !expected_args.is_empty()
            && expected_args.len() == template_params.len()
        {
            for (param, arg) in template_params.iter().zip(expected_args.iter()) {
                if !bindings.contains_key(param) {
                    let concrete = self.rewrite_type(arg, subst, type_params)?;
                    if !contains_unknown(&concrete) {
                        bindings.insert(param.clone(), concrete);
                    }
                }
            }
        } else if let Some((instantiated_template, args)) =
            self.instantiation_args.get(expected_name).cloned()
        {
            if instantiated_template == template_name {
                for (param, arg) in template_params.iter().zip(args.iter()) {
                    bindings.entry(param.clone()).or_insert_with(|| arg.clone());
                }
            }
        }
        Ok(())
    }

    /// Rewrite a type: substitute type parameters, instantiate
    /// generic named types, normalize struct vs enum.
    fn rewrite_type(&mut self, ty: &Type, subst: &Subst, type_params: &[String]) -> Result<Type> {
        match ty {
            Type::Generic(name) => Ok(subst.get(name).cloned().unwrap_or_else(|| ty.clone())),
            Type::Struct(name, args) | Type::Enum(name, args) => {
                if args.is_empty() {
                    if let Some(concrete) = subst.get(name) {
                        return Ok(concrete.clone());
                    }
                    if type_params.iter().any(|p| p == name) {
                        return Err(CompileError::new(format!(
                            "type parameter `{name}` has no concrete type here"
                        )));
                    }
                }
                let mut concrete_args = Vec::new();
                for arg in args {
                    concrete_args.push(self.rewrite_type(arg, subst, type_params)?);
                }
                if self.struct_templates.contains_key(name) {
                    let mangled = self.instantiate_struct(name, &concrete_args)?;
                    return Ok(Type::Struct(mangled, Vec::new()));
                }
                if self.enum_templates.contains_key(name) {
                    let mangled = self.instantiate_enum(name, &concrete_args)?;
                    return Ok(Type::Enum(mangled, Vec::new()));
                }
                if !concrete_args.is_empty() {
                    return Err(CompileError::new(format!(
                        "`{name}` is not a generic type, but type arguments were given"
                    )));
                }
                if self.enum_defs.contains_key(name) {
                    Ok(Type::Enum(name.clone(), Vec::new()))
                } else {
                    Ok(Type::Struct(name.clone(), Vec::new()))
                }
            }
            Type::Array(elem) => Ok(Type::Array(Box::new(
                self.rewrite_type(elem, subst, type_params)?,
            ))),
            Type::Func(params, ret) => {
                let mut concrete_params = Vec::new();
                for param in params {
                    concrete_params.push(self.rewrite_type(param, subst, type_params)?);
                }
                Ok(Type::Func(
                    concrete_params,
                    Box::new(self.rewrite_type(ret, subst, type_params)?),
                ))
            }
            other => Ok(other.clone()),
        }
    }

    fn instantiate_struct(&mut self, name: &str, args: &[Type]) -> Result<String> {
        let template = self.struct_templates.get(name).cloned().unwrap();
        if args.len() != template.type_params.len() {
            return Err(CompileError::new(format!(
                "struct `{name}` takes {} type argument(s), got {}",
                template.type_params.len(),
                args.len()
            )));
        }
        Self::check_instantiation_size("struct", name, args)?;
        let mangled = format!(
            "{name}__{}",
            args.iter().map(encode_type).collect::<Vec<_>>().join("__")
        );
        let already = self.check_mangled("struct", name, args, &mangled)?;
        self.instantiation_args
            .insert(mangled.clone(), (name.to_string(), args.to_vec()));
        if already || !self.instantiated.insert(mangled.clone()) {
            return Ok(mangled);
        }
        self.check_cap()?;
        let subst: Subst = template
            .type_params
            .iter()
            .cloned()
            .zip(args.iter().cloned())
            .collect();
        let mut def = StructDef {
            name: mangled.clone(),
            public: template.public,
            type_params: Vec::new(),
            fields: Vec::new(),
        };
        // Register before rewriting fields so recursive references work.
        self.struct_defs.insert(mangled.clone(), def.clone());
        for (field, ty) in &template.fields {
            let concrete = self.rewrite_type(ty, &subst, &template.type_params)?;
            def.fields.push((field.clone(), concrete));
        }
        self.struct_defs.insert(mangled.clone(), def.clone());
        self.concrete.structs.push(def);
        Ok(mangled)
    }

    fn instantiate_enum(&mut self, name: &str, args: &[Type]) -> Result<String> {
        let template = self.enum_templates.get(name).cloned().unwrap();
        if args.len() != template.type_params.len() {
            return Err(CompileError::new(format!(
                "enum `{name}` takes {} type argument(s), got {}",
                template.type_params.len(),
                args.len()
            )));
        }
        Self::check_instantiation_size("enum", name, args)?;
        let mangled = format!(
            "{name}__{}",
            args.iter().map(encode_type).collect::<Vec<_>>().join("__")
        );
        let already = self.check_mangled("enum", name, args, &mangled)?;
        self.instantiation_args
            .insert(mangled.clone(), (name.to_string(), args.to_vec()));
        if already || !self.instantiated.insert(mangled.clone()) {
            return Ok(mangled);
        }
        self.check_cap()?;
        let subst: Subst = template
            .type_params
            .iter()
            .cloned()
            .zip(args.iter().cloned())
            .collect();
        let mut def = EnumDef {
            name: mangled.clone(),
            public: template.public,
            type_params: Vec::new(),
            variants: Vec::new(),
        };
        self.enum_defs.insert(mangled.clone(), def.clone());
        for variant in &template.variants {
            let mut fields = Vec::new();
            for ty in &variant.fields {
                fields.push(self.rewrite_type(ty, &subst, &template.type_params)?);
            }
            def.variants.push(VariantDef { name: variant.name.clone(), fields });
        }
        self.enum_defs.insert(mangled.clone(), def.clone());
        self.concrete.enums.push(def);
        Ok(mangled)
    }

    fn instantiate_fn(&mut self, name: &str, args: &[Type]) -> Result<(String, Vec<Type>, Type)> {
        let template = self.fn_templates.get(name).cloned().unwrap();
        if args.len() != template.type_params.len() {
            return Err(CompileError::new(format!(
                "function `{name}` takes {} type argument(s), got {}",
                template.type_params.len(),
                args.len()
            )));
        }
        Self::check_instantiation_size("function", name, args)?;
        let mangled = format!(
            "{name}__{}",
            args.iter().map(encode_type).collect::<Vec<_>>().join("__")
        );
        let already = self.check_mangled("function", name, args, &mangled)?;
        let subst: Subst = template
            .type_params
            .iter()
            .cloned()
            .zip(args.iter().cloned())
            .collect();
        let mut param_types = Vec::new();
        for (_, ty) in &template.params {
            param_types.push(self.rewrite_type(ty, &subst, &template.type_params)?);
        }
        let ret = self.rewrite_type(&template.return_type, &subst, &template.type_params)?;
        if !already && self.instantiated.insert(mangled.clone()) {
            self.check_cap()?;
            self.fn_sigs
                .insert(mangled.clone(), (param_types.clone(), ret.clone()));
            let mut instance = template.clone();
            instance.name = mangled.clone();
            instance.type_params = Vec::new();
            let rewritten =
                self.rewrite_function(instance, &subst, &template.type_params)?;
            self.concrete.functions.push(rewritten);
        }
        Ok((mangled, param_types, ret))
    }

    fn rewrite_function(
        &mut self,
        mut f: Function,
        subst: &Subst,
        type_params: &[String],
    ) -> Result<Function> {
        let mut env: Env = vec![HashMap::new()];
        let mut params = Vec::new();
        for (name, ty) in &f.params {
            let concrete = self.rewrite_type(ty, subst, type_params)?;
            env[0].insert(name.clone(), concrete.clone());
            params.push((name.clone(), concrete));
        }
        f.params = params;
        f.return_type = self.rewrite_type(&f.return_type, subst, type_params)?;
        let ret = f.return_type.clone();
        f.body = self.rewrite_stmts(&f.body, &mut env, &ret, subst, type_params)?;
        Ok(f)
    }

    fn rewrite_stmts(
        &mut self,
        stmts: &[Stmt],
        env: &mut Env,
        ret: &Type,
        subst: &Subst,
        type_params: &[String],
    ) -> Result<Vec<Stmt>> {
        let mut out = Vec::new();
        for stmt in stmts {
            out.push(self.rewrite_stmt(stmt, env, ret, subst, type_params)?);
        }
        Ok(out)
    }

    fn rewrite_block(
        &mut self,
        stmts: &[Stmt],
        env: &mut Env,
        ret: &Type,
        subst: &Subst,
        type_params: &[String],
    ) -> Result<Vec<Stmt>> {
        env.push(HashMap::new());
        let result = self.rewrite_stmts(stmts, env, ret, subst, type_params);
        env.pop();
        result
    }

    fn rewrite_stmt(
        &mut self,
        stmt: &Stmt,
        env: &mut Env,
        ret: &Type,
        subst: &Subst,
        type_params: &[String],
    ) -> Result<Stmt> {
        match stmt {
            Stmt::Let { name, mutable, ty, init } => {
                let annotation = match ty {
                    Some(ty) => Some(self.rewrite_type(ty, subst, type_params)?),
                    None => None,
                };
                let (init, init_ty) =
                    self.rewrite_expr(init, env, annotation.as_ref(), subst, type_params)?;
                let declared = annotation.clone().unwrap_or(init_ty);
                env.last_mut().unwrap().insert(name.clone(), declared);
                Ok(Stmt::Let { name: name.clone(), mutable: *mutable, ty: annotation, init })
            }
            Stmt::Assign { name, expr } => {
                let expected = env_lookup(env, name);
                let (expr, _) =
                    self.rewrite_expr(expr, env, expected.as_ref(), subst, type_params)?;
                Ok(Stmt::Assign { name: name.clone(), expr })
            }
            Stmt::IndexAssign { target, index, expr } => {
                let (target, target_ty) =
                    self.rewrite_expr(target, env, None, subst, type_params)?;
                let (index, _) = self.rewrite_expr(index, env, None, subst, type_params)?;
                let elem = match &target_ty {
                    Type::Array(elem) => Some((**elem).clone()),
                    _ => None,
                };
                let (expr, _) =
                    self.rewrite_expr(expr, env, elem.as_ref(), subst, type_params)?;
                Ok(Stmt::IndexAssign { target, index, expr })
            }
            Stmt::FieldAssign { target, field, expr } => {
                let (target, target_ty) =
                    self.rewrite_expr(target, env, None, subst, type_params)?;
                let field_ty = match &target_ty {
                    Type::Struct(name, _) => self
                        .struct_defs
                        .get(name)
                        .and_then(|def| def.field_type(field).cloned()),
                    _ => None,
                };
                let (expr, _) =
                    self.rewrite_expr(expr, env, field_ty.as_ref(), subst, type_params)?;
                Ok(Stmt::FieldAssign { target, field: field.clone(), expr })
            }
            Stmt::Print(expr) => {
                let (expr, _) = self.rewrite_expr(expr, env, None, subst, type_params)?;
                Ok(Stmt::Print(expr))
            }
            Stmt::Return(Some(expr)) => {
                let (expr, _) =
                    self.rewrite_expr(expr, env, Some(ret), subst, type_params)?;
                Ok(Stmt::Return(Some(expr)))
            }
            Stmt::Return(None) => Ok(Stmt::Return(None)),
            Stmt::If { cond, then_block, else_block } => {
                let (cond, _) = self.rewrite_expr(cond, env, None, subst, type_params)?;
                let then_block = self.rewrite_block(then_block, env, ret, subst, type_params)?;
                let else_block = match else_block {
                    Some(block) => {
                        Some(self.rewrite_block(block, env, ret, subst, type_params)?)
                    }
                    None => None,
                };
                Ok(Stmt::If { cond, then_block, else_block })
            }
            Stmt::While { cond, body } => {
                let (cond, _) = self.rewrite_expr(cond, env, None, subst, type_params)?;
                let body = self.rewrite_block(body, env, ret, subst, type_params)?;
                Ok(Stmt::While { cond, body })
            }
            Stmt::For { var, start, end, body } => {
                let (start, _) = self.rewrite_expr(start, env, None, subst, type_params)?;
                let (end, _) = self.rewrite_expr(end, env, None, subst, type_params)?;
                env.push(HashMap::from([(var.clone(), Type::Int)]));
                let body = self.rewrite_stmts(body, env, ret, subst, type_params);
                env.pop();
                Ok(Stmt::For { var: var.clone(), start, end, body: body? })
            }
            Stmt::ForEach { var, iterable, body } => {
                let (iterable, iterable_ty) =
                    self.rewrite_expr(iterable, env, None, subst, type_params)?;
                let elem = match &iterable_ty {
                    Type::Array(elem) => (**elem).clone(),
                    _ => Type::Int,
                };
                env.push(HashMap::from([(var.clone(), elem)]));
                let body = self.rewrite_stmts(body, env, ret, subst, type_params);
                env.pop();
                Ok(Stmt::ForEach { var: var.clone(), iterable, body: body? })
            }
            Stmt::Break => Ok(Stmt::Break),
            Stmt::Continue => Ok(Stmt::Continue),
            Stmt::Match { scrutinee, arms } => {
                let (scrutinee, scrutinee_ty) =
                    self.rewrite_expr(scrutinee, env, None, subst, type_params)?;
                let mut out_arms = Vec::new();
                for arm in arms {
                    let (pattern, bindings) = self.rewrite_pattern(&arm.pattern, &scrutinee_ty);
                    env.push(bindings.into_iter().collect());
                    let body = self.rewrite_stmts(&arm.body, env, ret, subst, type_params);
                    env.pop();
                    out_arms.push(MatchArm { pattern, body: body? });
                }
                Ok(Stmt::Match { scrutinee, arms: out_arms })
            }
            Stmt::Expr(expr) => {
                let (expr, _) = self.rewrite_expr(expr, env, None, subst, type_params)?;
                Ok(Stmt::Expr(expr))
            }
            Stmt::Block(block) => Ok(Stmt::Block(
                self.rewrite_block(block, env, ret, subst, type_params)?,
            )),
        }
    }

    fn rewrite_pattern(
        &self,
        pattern: &Pattern,
        scrutinee_ty: &Type,
    ) -> (Pattern, Vec<(String, Type)>) {
        match pattern {
            Pattern::Wildcard => (Pattern::Wildcard, Vec::new()),
            Pattern::Variant { enum_name, variant, bindings } => {
                // A generic enum pattern names the template; the
                // scrutinee's concrete type names the instantiation.
                let concrete_name = match scrutinee_ty {
                    Type::Enum(name, _) => name.clone(),
                    _ => enum_name.clone(),
                };
                let binding_types = self
                    .enum_defs
                    .get(&concrete_name)
                    .and_then(|def| def.variant(variant))
                    .map(|v| v.fields.clone())
                    .unwrap_or_default();
                let bindings_with_types: Vec<(String, Type)> = bindings
                    .iter()
                    .cloned()
                    .zip(binding_types.into_iter().chain(std::iter::repeat(Type::Int)))
                    .filter(|(name, _)| name != "_")
                    .collect();
                (
                    Pattern::Variant {
                        enum_name: concrete_name,
                        variant: variant.clone(),
                        bindings: bindings.clone(),
                    },
                    bindings_with_types,
                )
            }
        }
    }

    fn rewrite_expr(
        &mut self,
        expr: &Expr,
        env: &mut Env,
        expected: Option<&Type>,
        subst: &Subst,
        type_params: &[String],
    ) -> Result<(Expr, Type)> {
        match expr {
            Expr::Int(v) => Ok((Expr::Int(*v), Type::Int)),
            Expr::Float(v) => Ok((Expr::Float(*v), Type::Float)),
            Expr::Bool(v) => Ok((Expr::Bool(*v), Type::Bool)),
            Expr::Str(s) => Ok((Expr::Str(s.clone()), Type::Str)),
            Expr::Var(name) => {
                if let Some(ty) = env_lookup(env, name) {
                    return Ok((Expr::Var(name.clone()), ty));
                }
                // Named function as a value.
                if let Some(template) = self.fn_templates.get(name).cloned() {
                    let mut bindings = Subst::new();
                    if let Some(Type::Func(params, ret)) = expected {
                        for (template_param, actual) in
                            template.params.iter().map(|(_, t)| t).zip(params.iter())
                        {
                            unify(template_param, actual, &template.type_params, &mut bindings, &self.instantiation_args);
                        }
                        unify(&template.return_type, ret, &template.type_params, &mut bindings, &self.instantiation_args);
                    }
                    let args = collect_type_args(&template.type_params, &bindings).ok_or_else(|| {
                        CompileError::new(format!(
                            "cannot infer type arguments for generic function `{name}` used as a value; annotate the expected function type"
                        ))
                    })?;
                    let (mangled, params, ret) = self.instantiate_fn(name, &args)?;
                    return Ok((Expr::Var(mangled), Type::Func(params, Box::new(ret))));
                }
                if let Some((params, ret)) = self.fn_sigs.get(name).cloned() {
                    return Ok((Expr::Var(name.clone()), Type::Func(params, Box::new(ret))));
                }
                // Unknown name: let the checker report it.
                Ok((Expr::Var(name.clone()), expected.cloned().unwrap_or(Type::Int)))
            }
            Expr::Unary { op, expr } => {
                let (expr, ty) = self.rewrite_expr(expr, env, None, subst, type_params)?;
                let result = if *op == UnOp::Not { Type::Bool } else { ty };
                Ok((Expr::Unary { op: *op, expr: Box::new(expr) }, result))
            }
            Expr::Binary { op, left, right } => {
                let (left, lt) = self.rewrite_expr(left, env, None, subst, type_params)?;
                let (right, _rt) = self.rewrite_expr(right, env, None, subst, type_params)?;
                let result = if op.is_comparison() || matches!(op, BinOp::And | BinOp::Or) {
                    Type::Bool
                } else {
                    lt
                };
                Ok((
                    Expr::Binary { op: *op, left: Box::new(left), right: Box::new(right) },
                    result,
                ))
            }
            Expr::ArrayLit { elems, .. } => {
                let expected_elem = match expected {
                    Some(Type::Array(elem)) => Some((**elem).clone()),
                    _ => None,
                };
                let mut out = Vec::new();
                let mut elem_ty = expected_elem.clone();
                for elem in elems {
                    let (elem, ty) = self.rewrite_expr(
                        elem,
                        env,
                        elem_ty.as_ref(),
                        subst,
                        type_params,
                    )?;
                    if elem_ty.is_none() {
                        elem_ty = Some(ty);
                    }
                    out.push(elem);
                }
                let elem_ty = elem_ty.unwrap_or(Type::Generic("__unknown".to_string()));
                Ok((
                    Expr::ArrayLit { elems: out, elem_type: None },
                    Type::Array(Box::new(elem_ty)),
                ))
            }
            Expr::Index { target, index } => {
                let (target, target_ty) =
                    self.rewrite_expr(target, env, None, subst, type_params)?;
                let (index, _) = self.rewrite_expr(index, env, None, subst, type_params)?;
                let elem = match &target_ty {
                    Type::Array(elem) => (**elem).clone(),
                    _ => Type::Int,
                };
                Ok((
                    Expr::Index { target: Box::new(target), index: Box::new(index) },
                    elem,
                ))
            }
            Expr::Field { target, field } => {
                let (target, target_ty) =
                    self.rewrite_expr(target, env, None, subst, type_params)?;
                let field_ty = match &target_ty {
                    Type::Struct(name, _) => self
                        .struct_defs
                        .get(name)
                        .and_then(|def| def.field_type(field).cloned())
                        .unwrap_or(Type::Int),
                    _ => Type::Int,
                };
                Ok((
                    Expr::Field { target: Box::new(target), field: field.clone() },
                    field_ty,
                ))
            }
            Expr::Lambda { params, return_type, body } => {
                let mut concrete_params = Vec::new();
                let mut lambda_env = env.clone();
                lambda_env.push(HashMap::new());
                for (name, ty) in params {
                    let concrete = self.rewrite_type(ty, subst, type_params)?;
                    lambda_env
                        .last_mut()
                        .unwrap()
                        .insert(name.clone(), concrete.clone());
                    concrete_params.push((name.clone(), concrete));
                }
                let concrete_ret = self.rewrite_type(return_type, subst, type_params)?;
                let body = self.rewrite_stmts(
                    body,
                    &mut lambda_env,
                    &concrete_ret,
                    subst,
                    type_params,
                )?;
                let ty = Type::Func(
                    concrete_params.iter().map(|(_, t)| t.clone()).collect(),
                    Box::new(concrete_ret.clone()),
                );
                Ok((
                    Expr::Lambda {
                        params: concrete_params,
                        return_type: concrete_ret,
                        body,
                    },
                    ty,
                ))
            }
            Expr::CallExpr { callee, args } => {
                let (callee, callee_ty) =
                    self.rewrite_expr(callee, env, None, subst, type_params)?;
                let (params, ret) = match &callee_ty {
                    Type::Func(params, ret) => (params.clone(), (**ret).clone()),
                    _ => (Vec::new(), Type::Int),
                };
                let mut out_args = Vec::new();
                for (i, arg) in args.iter().enumerate() {
                    let (arg, _) =
                        self.rewrite_expr(arg, env, params.get(i), subst, type_params)?;
                    out_args.push(arg);
                }
                Ok((Expr::CallExpr { callee: Box::new(callee), args: out_args }, ret))
            }
            Expr::Match { scrutinee, arms } => {
                let (scrutinee, scrutinee_ty) =
                    self.rewrite_expr(scrutinee, env, None, subst, type_params)?;
                let mut out_arms = Vec::new();
                let mut result_ty = expected.cloned();
                for arm in arms {
                    let (pattern, bindings) = self.rewrite_pattern(&arm.pattern, &scrutinee_ty);
                    env.push(bindings.into_iter().collect());
                    let rewritten =
                        self.rewrite_expr(&arm.expr, env, result_ty.as_ref(), subst, type_params);
                    env.pop();
                    let (arm_expr, arm_ty) = rewritten?;
                    if result_ty.is_none() {
                        result_ty = Some(arm_ty);
                    }
                    out_arms.push(MatchExprArm { pattern, expr: arm_expr });
                }
                Ok((
                    Expr::Match { scrutinee: Box::new(scrutinee), arms: out_arms },
                    result_ty.unwrap_or(Type::Int),
                ))
            }
            Expr::StructLit { name, type_args, fields } => {
                self.rewrite_struct_lit(name, type_args, fields, env, expected, subst, type_params)
            }
            Expr::EnumLit { enum_name, type_args, variant, args } => self.rewrite_enum_lit(
                enum_name,
                type_args,
                variant,
                args,
                env,
                expected,
                subst,
                type_params,
            ),
            Expr::Call { name, type_args, args } => {
                self.rewrite_call(name, type_args, args, env, expected, subst, type_params)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn rewrite_struct_lit(
        &mut self,
        name: &str,
        type_args: &[Type],
        fields: &[(String, Expr)],
        env: &mut Env,
        expected: Option<&Type>,
        subst: &Subst,
        type_params: &[String],
    ) -> Result<(Expr, Type)> {
        if let Some(template) = self.struct_templates.get(name).cloned() {
            if !type_args.is_empty() && type_args.len() != template.type_params.len() {
                return Err(CompileError::new(format!(
                    "struct `{name}` takes {} type argument(s), got {}",
                    template.type_params.len(),
                    type_args.len()
                )));
            }
            let mut bindings = Subst::new();
            // Field values already rewritten while inferring the
            // type arguments. Reusing them (instead of rewriting
            // every field a second time with its concrete type)
            // keeps deeply nested generic literals linear instead
            // of exponential: each nesting level used to rewrite
            // the whole inner expression twice.
            let mut inferred: HashMap<String, Expr> = HashMap::new();
            if !type_args.is_empty() {
                for (param, arg) in template.type_params.iter().zip(type_args.iter()) {
                    bindings.insert(
                        param.clone(),
                        self.rewrite_type(arg, subst, type_params)?,
                    );
                }
            } else {
                // The expected type usually determines the type
                // arguments on its own; only infer from the field
                // values when it does not.
                self.bindings_from_expected(
                    name,
                    &template.type_params,
                    expected,
                    subst,
                    type_params,
                    &mut bindings,
                )?;
                if collect_type_args(&template.type_params, &bindings).is_none() {
                    for (field, value) in fields {
                        if let Some(field_ty) = template.field_type(field).cloned() {
                            let hint =
                                substitute_type(&field_ty, &bindings, &template.type_params);
                            let hint = if contains_unknown(&hint) {
                                None
                            } else {
                                Some(hint)
                            };
                            let (rewritten, value_ty) = self.rewrite_expr(
                                value,
                                env,
                                hint.as_ref(),
                                subst,
                                type_params,
                            )?;
                            unify(
                                &field_ty,
                                &value_ty,
                                &template.type_params,
                                &mut bindings,
                                &self.instantiation_args,
                            );
                            inferred.insert(field.clone(), rewritten);
                        }
                    }
                }
            }
            let args = collect_type_args(&template.type_params, &bindings).ok_or_else(|| {
                CompileError::new(format!(
                    "cannot infer type arguments for generic struct `{name}`; write `{name}<...>`"
                ))
            })?;
            let mangled = self.instantiate_struct(name, &args)?;
            let def = self.struct_defs.get(&mangled).cloned().unwrap();
            let mut out_fields = Vec::new();
            for (field, value) in fields {
                if let Some(rewritten) = inferred.remove(field) {
                    out_fields.push((field.clone(), rewritten));
                } else {
                    let field_ty = def.field_type(field).cloned();
                    let (value, _) =
                        self.rewrite_expr(value, env, field_ty.as_ref(), subst, type_params)?;
                    out_fields.push((field.clone(), value));
                }
            }
            return Ok((
                Expr::StructLit { name: mangled.clone(), type_args: Vec::new(), fields: out_fields },
                Type::Struct(mangled, Vec::new()),
            ));
        }
        if !type_args.is_empty() {
            return Err(CompileError::new(if self.struct_defs.contains_key(name) {
                format!("`{name}` is not a generic struct, but type arguments were given")
            } else {
                format!("unknown struct `{name}`")
            }));
        }
        let def = self.struct_defs.get(name).cloned();
        let mut out_fields = Vec::new();
        for (field, value) in fields {
            let field_ty = def.as_ref().and_then(|d| d.field_type(field).cloned());
            let (value, _) =
                self.rewrite_expr(value, env, field_ty.as_ref(), subst, type_params)?;
            out_fields.push((field.clone(), value));
        }
        Ok((
            Expr::StructLit {
                name: name.to_string(),
                type_args: Vec::new(),
                fields: out_fields,
            },
            Type::Struct(name.to_string(), Vec::new()),
        ))
    }

    #[allow(clippy::too_many_arguments)]
    fn rewrite_enum_lit(
        &mut self,
        enum_name: &str,
        type_args: &[Type],
        variant: &str,
        args: &[Expr],
        env: &mut Env,
        expected: Option<&Type>,
        subst: &Subst,
        type_params: &[String],
    ) -> Result<(Expr, Type)> {
        if let Some(template) = self.enum_templates.get(enum_name).cloned() {
            if !type_args.is_empty() && type_args.len() != template.type_params.len() {
                return Err(CompileError::new(format!(
                    "enum `{enum_name}` takes {} type argument(s), got {}",
                    template.type_params.len(),
                    type_args.len()
                )));
            }
            let mut bindings = Subst::new();
            // Arguments already rewritten while inferring the type
            // arguments; reused below so nested generic literals
            // are rewritten once per level, not twice (which made
            // compile time exponential in the nesting depth).
            let mut inferred: Vec<Option<Expr>> =
                (0..args.len()).map(|_| None).collect();
            if !type_args.is_empty() {
                for (param, arg) in template.type_params.iter().zip(type_args.iter()) {
                    bindings.insert(
                        param.clone(),
                        self.rewrite_type(arg, subst, type_params)?,
                    );
                }
            } else {
                // Expected type first: it usually determines the
                // type arguments (and is the only way to type
                // e.g. `let x: Option<int> = Option::None;`).
                self.bindings_from_expected(
                    enum_name,
                    &template.type_params,
                    expected,
                    subst,
                    type_params,
                    &mut bindings,
                )?;
                if collect_type_args(&template.type_params, &bindings).is_none() {
                    if let Some(variant_def) = template.variant(variant).cloned() {
                        for (i, (payload_ty, arg)) in
                            variant_def.fields.iter().zip(args.iter()).enumerate()
                        {
                            let hint = substitute_type(
                                payload_ty,
                                &bindings,
                                &template.type_params,
                            );
                            let hint = if contains_unknown(&hint) {
                                None
                            } else {
                                Some(hint)
                            };
                            let (rewritten, arg_ty) = self.rewrite_expr(
                                arg,
                                env,
                                hint.as_ref(),
                                subst,
                                type_params,
                            )?;
                            unify(
                                payload_ty,
                                &arg_ty,
                                &template.type_params,
                                &mut bindings,
                                &self.instantiation_args,
                            );
                            inferred[i] = Some(rewritten);
                        }
                    }
                }
            }
            let type_args = collect_type_args(&template.type_params, &bindings).ok_or_else(|| {
                CompileError::new(format!(
                    "cannot infer type arguments for generic enum `{enum_name}`; annotate the expected type or write `{enum_name}<...>::{variant}`"
                ))
            })?;
            let mangled = self.instantiate_enum(enum_name, &type_args)?;
            let payload_types = self
                .enum_defs
                .get(&mangled)
                .and_then(|def| def.variant(variant))
                .map(|v| v.fields.clone())
                .unwrap_or_default();
            let mut out_args = Vec::new();
            for (i, arg) in args.iter().enumerate() {
                if let Some(rewritten) = inferred[i].take() {
                    out_args.push(rewritten);
                } else {
                    let (arg, _) = self.rewrite_expr(
                        arg,
                        env,
                        payload_types.get(i),
                        subst,
                        type_params,
                    )?;
                    out_args.push(arg);
                }
            }
            return Ok((
                Expr::EnumLit {
                    enum_name: mangled.clone(),
                    type_args: Vec::new(),
                    variant: variant.to_string(),
                    args: out_args,
                },
                Type::Enum(mangled, Vec::new()),
            ));
        }
        if !type_args.is_empty() {
            return Err(CompileError::new(if self.enum_defs.contains_key(enum_name) {
                format!("`{enum_name}` is not a generic enum, but type arguments were given")
            } else {
                format!("unknown enum `{enum_name}`")
            }));
        }
        let payload_types = self
            .enum_defs
            .get(enum_name)
            .and_then(|def| def.variant(variant))
            .map(|v| v.fields.clone())
            .unwrap_or_default();
        let mut out_args = Vec::new();
        for (i, arg) in args.iter().enumerate() {
            let (arg, _) =
                self.rewrite_expr(arg, env, payload_types.get(i), subst, type_params)?;
            out_args.push(arg);
        }
        Ok((
            Expr::EnumLit {
                enum_name: enum_name.to_string(),
                type_args: Vec::new(),
                variant: variant.to_string(),
                args: out_args,
            },
            Type::Enum(enum_name.to_string(), Vec::new()),
        ))
    }

    #[allow(clippy::too_many_arguments)]
    fn rewrite_call(
        &mut self,
        name: &str,
        type_args: &[Type],
        args: &[Expr],
        env: &mut Env,
        expected: Option<&Type>,
        subst: &Subst,
        type_params: &[String],
    ) -> Result<(Expr, Type)> {
        // Call through a closure variable.
        if let Some(Type::Func(params, ret)) = env_lookup(env, name) {
            if !type_args.is_empty() {
                return Err(CompileError::new(format!(
                    "`{name}` is not a generic function, but type arguments were given"
                )));
            }
            let mut out_args = Vec::new();
            for (i, arg) in args.iter().enumerate() {
                let (arg, _) = self.rewrite_expr(arg, env, params.get(i), subst, type_params)?;
                out_args.push(arg);
            }
            return Ok((
                Expr::CallExpr { callee: Box::new(Expr::Var(name.to_string())), args: out_args },
                (*ret).clone(),
            ));
        }
        if is_builtin(name) {
            if !type_args.is_empty() {
                return Err(CompileError::new(format!(
                    "`{name}` is a built-in function and does not take type arguments"
                )));
            }
            return self.rewrite_builtin_call(name, args, env, subst, type_params);
        }
        if let Some(template) = self.fn_templates.get(name).cloned() {
            if !type_args.is_empty() && type_args.len() != template.type_params.len() {
                return Err(CompileError::new(format!(
                    "function `{name}` takes {} type argument(s), got {}",
                    template.type_params.len(),
                    type_args.len()
                )));
            }
            let mut bindings = Subst::new();
            // Arguments already rewritten while inferring the type
            // arguments; reused below so nested generic calls are
            // rewritten once per level, not twice (which made
            // compile time exponential in the nesting depth).
            let mut inferred: Vec<Option<Expr>> =
                (0..args.len()).map(|_| None).collect();
            if !type_args.is_empty() {
                for (param, arg) in template.type_params.iter().zip(type_args.iter()) {
                    bindings.insert(
                        param.clone(),
                        self.rewrite_type(arg, subst, type_params)?,
                    );
                }
            } else {
                // The expected return type may determine the type
                // arguments before looking at the arguments.
                if let Some(expected) = expected {
                    unify(
                        &template.return_type,
                        expected,
                        &template.type_params,
                        &mut bindings,
                        &self.instantiation_args,
                    );
                }
                if collect_type_args(&template.type_params, &bindings).is_none() {
                    for (i, ((_, param_ty), arg)) in
                        template.params.iter().zip(args.iter()).enumerate()
                    {
                        // Expected type for this argument if already known.
                        let hint =
                            substitute_type(param_ty, &bindings, &template.type_params);
                        let hint = if contains_unknown(&hint) {
                            None
                        } else {
                            Some(hint)
                        };
                        let (rewritten, arg_ty) = self.rewrite_expr(
                            arg,
                            env,
                            hint.as_ref(),
                            subst,
                            type_params,
                        )?;
                        unify(
                            param_ty,
                            &arg_ty,
                            &template.type_params,
                            &mut bindings,
                            &self.instantiation_args,
                        );
                        inferred[i] = Some(rewritten);
                    }
                }
            }
            let type_args = collect_type_args(&template.type_params, &bindings).ok_or_else(|| {
                CompileError::new(format!(
                    "cannot infer type arguments for generic function `{name}`; write `{name}::<...>(...)`"
                ))
            })?;
            let (mangled, param_types, ret) = self.instantiate_fn(name, &type_args)?;
            let mut out_args = Vec::new();
            for (i, arg) in args.iter().enumerate() {
                if let Some(rewritten) = inferred[i].take() {
                    out_args.push(rewritten);
                } else {
                    let (arg, _) =
                        self.rewrite_expr(arg, env, param_types.get(i), subst, type_params)?;
                    out_args.push(arg);
                }
            }
            return Ok((
                Expr::Call { name: mangled, type_args: Vec::new(), args: out_args },
                ret,
            ));
        }
        if !type_args.is_empty() {
            return Err(CompileError::new(format!(
                "`{name}` is not a generic function, but type arguments were given"
            )));
        }
        let (param_types, ret) = self
            .fn_sigs
            .get(name)
            .cloned()
            .unwrap_or_else(|| (Vec::new(), expected.cloned().unwrap_or(Type::Int)));
        let mut out_args = Vec::new();
        for (i, arg) in args.iter().enumerate() {
            let (arg, _) = self.rewrite_expr(arg, env, param_types.get(i), subst, type_params)?;
            out_args.push(arg);
        }
        Ok((
            Expr::Call { name: name.to_string(), type_args: Vec::new(), args: out_args },
            ret,
        ))
    }

    fn rewrite_builtin_call(
        &mut self,
        name: &str,
        args: &[Expr],
        env: &mut Env,
        subst: &Subst,
        type_params: &[String],
    ) -> Result<(Expr, Type)> {
        let mut out_args = Vec::new();
        let mut arg_types = Vec::new();
        for arg in args {
            // `push` value gets its expected type from the array.
            let hint = if name == "push" && out_args.len() == 1 {
                match &arg_types[0] {
                    Type::Array(elem) => Some((**elem).clone()),
                    _ => None,
                }
            } else {
                None
            };
            let (arg, ty) = self.rewrite_expr(arg, env, hint.as_ref(), subst, type_params)?;
            out_args.push(arg);
            arg_types.push(ty);
        }
        let ret = match name {
            "len" => Type::Int,
            "push" => Type::Void,
            "pop" => match arg_types.first() {
                Some(Type::Array(elem)) => (**elem).clone(),
                _ => Type::Int,
            },
            "int" => Type::Int,
            "float" => Type::Float,
            _ => builtin_return_type(name, &arg_types),
        };
        Ok((
            Expr::Call { name: name.to_string(), type_args: Vec::new(), args: out_args },
            ret,
        ))
    }
}

/// Return type of a stdlib primitive builtin (see checker::call_type).
fn builtin_return_type(name: &str, _arg_types: &[Type]) -> Type {
    match name {
        "args" | "split" => Type::Array(Box::new(Type::Str)),
        "read_line" | "read_file" | "substr" | "to_string" | "upper" | "lower"
        | "trim" | "join" | "char_at" => Type::Str,
        "write_file" | "exit" | "print_str" => Type::Void,
        "sqrt" | "pow" | "parse_float" => Type::Float,
        _ => Type::Int,
    }
}

fn contains_unknown(ty: &Type) -> bool {
    match ty {
        Type::Generic(_) => true,
        Type::Struct(_, args) | Type::Enum(_, args) => args.iter().any(contains_unknown),
        Type::Array(elem) => contains_unknown(elem),
        Type::Func(params, ret) => {
            params.iter().any(contains_unknown) || contains_unknown(ret)
        }
        _ => false,
    }
}

fn substitute_type(ty: &Type, subst: &Subst, type_params: &[String]) -> Type {
    match ty {
        Type::Generic(name) => subst.get(name).cloned().unwrap_or_else(|| ty.clone()),
        Type::Struct(name, args) => {
            if args.is_empty() {
                if let Some(concrete) = subst.get(name) {
                    return concrete.clone();
                }
                if type_params.iter().any(|p| p == name) {
                    return Type::Generic(name.clone());
                }
            }
            Type::Struct(
                name.clone(),
                args.iter().map(|a| substitute_type(a, subst, type_params)).collect(),
            )
        }
        Type::Enum(name, args) => Type::Enum(
            name.clone(),
            args.iter().map(|a| substitute_type(a, subst, type_params)).collect(),
        ),
        Type::Array(elem) => {
            Type::Array(Box::new(substitute_type(elem, subst, type_params)))
        }
        Type::Func(params, ret) => Type::Func(
            params.iter().map(|p| substitute_type(p, subst, type_params)).collect(),
            Box::new(substitute_type(ret, subst, type_params)),
        ),
        other => other.clone(),
    }
}

/// Unify a template type (may mention type parameters) with a
/// concrete type, recording bindings. Mismatches are left for the
/// type checker to report after instantiation.
fn unify(
    template: &Type,
    actual: &Type,
    type_params: &[String],
    bindings: &mut Subst,
    instantiation_args: &HashMap<String, (String, Vec<Type>)>,
) {
    match template {
        Type::Generic(name) => {
            if !contains_unknown(actual) {
                bindings.entry(name.clone()).or_insert_with(|| actual.clone());
            }
        }
        Type::Struct(name, args) if args.is_empty() && type_params.iter().any(|p| p == name) => {
            if !contains_unknown(actual) {
                bindings.entry(name.clone()).or_insert_with(|| actual.clone());
            }
        }
        Type::Struct(name, args) | Type::Enum(name, args) => {
            let actual_args = match actual {
                Type::Struct(actual_name, actual_args)
                | Type::Enum(actual_name, actual_args) => {
                    if actual_name == name {
                        Some(actual_args.clone())
                    } else if let Some((template_name, args)) =
                        instantiation_args.get(actual_name)
                    {
                        if template_name == name {
                            Some(args.clone())
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                }
                _ => None,
            };
            if let Some(actual_args) = actual_args {
                for (template_arg, actual_arg) in args.iter().zip(actual_args.iter()) {
                    unify(template_arg, actual_arg, type_params, bindings, instantiation_args);
                }
            }
        }
        Type::Array(elem) => {
            if let Type::Array(actual_elem) = actual {
                unify(elem, actual_elem, type_params, bindings, instantiation_args);
            }
        }
        Type::Func(params, ret) => {
            if let Type::Func(actual_params, actual_ret) = actual {
                for (template_param, actual_param) in params.iter().zip(actual_params.iter()) {
                    unify(template_param, actual_param, type_params, bindings, instantiation_args);
                }
                unify(ret, actual_ret, type_params, bindings, instantiation_args);
            }
        }
        _ => {}
    }
}

fn collect_type_args(type_params: &[String], bindings: &Subst) -> Option<Vec<Type>> {
    let mut args = Vec::new();
    for param in type_params {
        match bindings.get(param) {
            Some(ty) if !contains_unknown(ty) => args.push(ty.clone()),
            _ => return None,
        }
    }
    Some(args)
}

// ---------------------------------------------------------------------
// Defunctionalization
// ---------------------------------------------------------------------

#[derive(Clone, PartialEq)]
enum ClosureVariant {
    Lambda {
        params: Vec<(String, Type)>,
        body: Vec<Stmt>,
        captures: Vec<(String, Type)>,
    },
    FunctionRef(String),
}

#[derive(Clone)]
struct ClosureSig {
    params: Vec<Type>,
    return_type: Type,
    variants: Vec<ClosureVariant>,
}

struct Defunc {
    sigs: Vec<ClosureSig>,
    sig_ids: HashMap<String, usize>,
    fn_sigs: HashMap<String, (Vec<Type>, Type)>,
    struct_defs: HashMap<String, StructDef>,
    enum_defs: HashMap<String, EnumDef>,
}

fn defunctionalize(program: Program) -> Result<Program> {
    let mut defunc = Defunc {
        sigs: Vec::new(),
        sig_ids: HashMap::new(),
        fn_sigs: program
            .functions
            .iter()
            .map(|f| {
                (
                    f.name.clone(),
                    (
                        f.params.iter().map(|(_, t)| t.clone()).collect(),
                        f.return_type.clone(),
                    ),
                )
            })
            .collect(),
        struct_defs: program
            .structs
            .iter()
            .map(|s| (s.name.clone(), s.clone()))
            .collect(),
        enum_defs: program
            .enums
            .iter()
            .map(|e| (e.name.clone(), e.clone()))
            .collect(),
    };
    let mut out = Program {
        functions: Vec::new(),
        structs: Vec::new(),
        enums: Vec::new(),
        imports: Vec::new(),
    };
    for mut st in program.structs {
        for (_, ty) in st.fields.iter_mut() {
            *ty = defunc.rewrite_type(ty);
        }
        out.structs.push(st);
    }
    for mut en in program.enums {
        for variant in en.variants.iter_mut() {
            for ty in variant.fields.iter_mut() {
                *ty = defunc.rewrite_type(ty);
            }
        }
        out.enums.push(en);
    }
    for f in program.functions {
        out.functions.push(defunc.rewrite_function(f, &HashMap::new())?);
    }
    // Generate dispatch functions; transforming their bodies can
    // register further signatures/variants (nested closures), so
    // regenerate until every dispatch covers every variant.
    let mut dispatches: HashMap<usize, Function> = HashMap::new();
    let mut dispatched_variants: HashMap<usize, usize> = HashMap::new();
    loop {
        let mut changed = false;
        for sig_id in 0..defunc.sigs.len() {
            if dispatched_variants.get(&sig_id) != Some(&defunc.sigs[sig_id].variants.len()) {
                let variant_count = defunc.sigs[sig_id].variants.len();
                let dispatch = defunc.make_dispatch(sig_id)?;
                dispatches.insert(sig_id, dispatch);
                dispatched_variants.insert(sig_id, variant_count);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    for sig_id in 0..defunc.sigs.len() {
        if let Some(dispatch) = dispatches.remove(&sig_id) {
            out.functions.push(dispatch);
        }
    }
    // Environment structs and closure enums, now that variants are final.
    for (sig_id, sig) in defunc.sigs.clone().iter().enumerate() {
        let mut variants = Vec::new();
        for (variant_id, variant) in sig.variants.iter().enumerate() {
            match variant {
                ClosureVariant::Lambda { captures, .. } if !captures.is_empty() => {
                    let env_name = format!("ClosureEnv{sig_id}_{variant_id}");
                    out.structs.push(StructDef {
                        name: env_name.clone(),
                        public: false,
                        type_params: Vec::new(),
                        fields: captures
                            .iter()
                            .map(|(name, ty)| (name.clone(), defunc.rewrite_type(ty)))
                            .collect(),
                    });
                    variants.push(VariantDef {
                        name: format!("V{variant_id}"),
                        fields: vec![Type::Struct(env_name, Vec::new())],
                    });
                }
                _ => variants.push(VariantDef {
                    name: format!("V{variant_id}"),
                    fields: Vec::new(),
                }),
            }
        }
        if variants.is_empty() {
            variants.push(VariantDef { name: "V0".to_string(), fields: Vec::new() });
        }
        out.enums.push(EnumDef {
            name: format!("Closure{sig_id}"),
            public: false,
            type_params: Vec::new(),
            variants,
        });
    }
    Ok(out)
}

impl Defunc {
    fn sig_id(&mut self, params: &[Type], return_type: &Type) -> usize {
        let key = format!(
            "{}->{}",
            params.iter().map(encode_type).collect::<Vec<_>>().join(","),
            encode_type(return_type)
        );
        if let Some(id) = self.sig_ids.get(&key) {
            return *id;
        }
        let id = self.sigs.len();
        self.sig_ids.insert(key, id);
        self.sigs.push(ClosureSig {
            params: params.to_vec(),
            return_type: return_type.clone(),
            variants: Vec::new(),
        });
        id
    }

    fn rewrite_type(&mut self, ty: &Type) -> Type {
        match ty {
            Type::Func(params, ret) => {
                let params: Vec<Type> =
                    params.iter().map(|p| self.rewrite_type(p)).collect();
                let ret = self.rewrite_type(ret);
                let id = self.sig_id(&params, &ret);
                Type::Enum(format!("Closure{id}"), Vec::new())
            }
            Type::Array(elem) => Type::Array(Box::new(self.rewrite_type(elem))),
            Type::Struct(name, args) => Type::Struct(
                name.clone(),
                args.iter().map(|a| self.rewrite_type(a)).collect(),
            ),
            Type::Enum(name, args) => Type::Enum(
                name.clone(),
                args.iter().map(|a| self.rewrite_type(a)).collect(),
            ),
            other => other.clone(),
        }
    }

    fn rewrite_function(
        &mut self,
        mut f: Function,
        captures: &HashMap<String, String>,
    ) -> Result<Function> {
        let mut env: Env = vec![HashMap::new()];
        let mut params = Vec::new();
        for (name, ty) in &f.params {
            env[0].insert(name.clone(), ty.clone());
            params.push((name.clone(), self.rewrite_type(ty)));
        }
        f.params = params;
        f.return_type = self.rewrite_type(&f.return_type);
        f.body = self.rewrite_stmts(&f.body, &mut env, captures)?;
        Ok(f)
    }

    fn rewrite_stmts(
        &mut self,
        stmts: &[Stmt],
        env: &mut Env,
        captures: &HashMap<String, String>,
    ) -> Result<Vec<Stmt>> {
        let mut out = Vec::new();
        for stmt in stmts {
            out.push(self.rewrite_stmt(stmt, env, captures)?);
        }
        Ok(out)
    }

    fn rewrite_block(
        &mut self,
        stmts: &[Stmt],
        env: &mut Env,
        captures: &HashMap<String, String>,
    ) -> Result<Vec<Stmt>> {
        env.push(HashMap::new());
        let result = self.rewrite_stmts(stmts, env, captures);
        env.pop();
        result
    }

    fn rewrite_stmt(
        &mut self,
        stmt: &Stmt,
        env: &mut Env,
        captures: &HashMap<String, String>,
    ) -> Result<Stmt> {
        match stmt {
            Stmt::Let { name, mutable, ty, init } => {
                let (init, init_ty) = self.rewrite_expr(init, env, captures)?;
                env.last_mut()
                    .unwrap()
                    .insert(name.clone(), ty.clone().unwrap_or(init_ty));
                Ok(Stmt::Let {
                    name: name.clone(),
                    mutable: *mutable,
                    ty: ty.as_ref().map(|ty| self.rewrite_type(ty)),
                    init,
                })
            }
            Stmt::Assign { name, expr } => {
                let (expr, _) = self.rewrite_expr(expr, env, captures)?;
                if let Some(env_var) = captures.get(name) {
                    let shadowed =
                        env.iter().skip(1).any(|scope| scope.contains_key(name));
                    if !shadowed {
                        return Ok(Stmt::FieldAssign {
                            target: Expr::Var(env_var.clone()),
                            field: name.clone(),
                            expr,
                        });
                    }
                }
                Ok(Stmt::Assign { name: name.clone(), expr })
            }
            Stmt::IndexAssign { target, index, expr } => {
                let (target, _) = self.rewrite_expr(target, env, captures)?;
                let (index, _) = self.rewrite_expr(index, env, captures)?;
                let (expr, _) = self.rewrite_expr(expr, env, captures)?;
                Ok(Stmt::IndexAssign { target, index, expr })
            }
            Stmt::FieldAssign { target, field, expr } => {
                let (target, _) = self.rewrite_expr(target, env, captures)?;
                let (expr, _) = self.rewrite_expr(expr, env, captures)?;
                Ok(Stmt::FieldAssign { target, field: field.clone(), expr })
            }
            Stmt::Print(expr) => {
                let (expr, _) = self.rewrite_expr(expr, env, captures)?;
                Ok(Stmt::Print(expr))
            }
            Stmt::Return(Some(expr)) => {
                let (expr, _) = self.rewrite_expr(expr, env, captures)?;
                Ok(Stmt::Return(Some(expr)))
            }
            Stmt::Return(None) => Ok(Stmt::Return(None)),
            Stmt::If { cond, then_block, else_block } => {
                let (cond, _) = self.rewrite_expr(cond, env, captures)?;
                let then_block = self.rewrite_block(then_block, env, captures)?;
                let else_block = match else_block {
                    Some(block) => Some(self.rewrite_block(block, env, captures)?),
                    None => None,
                };
                Ok(Stmt::If { cond, then_block, else_block })
            }
            Stmt::While { cond, body } => {
                let (cond, _) = self.rewrite_expr(cond, env, captures)?;
                let body = self.rewrite_block(body, env, captures)?;
                Ok(Stmt::While { cond, body })
            }
            Stmt::For { var, start, end, body } => {
                let (start, _) = self.rewrite_expr(start, env, captures)?;
                let (end, _) = self.rewrite_expr(end, env, captures)?;
                env.push(HashMap::from([(var.clone(), Type::Int)]));
                let body = self.rewrite_stmts(body, env, captures);
                env.pop();
                Ok(Stmt::For { var: var.clone(), start, end, body: body? })
            }
            Stmt::ForEach { var, iterable, body } => {
                let (iterable, iterable_ty) = self.rewrite_expr(iterable, env, captures)?;
                let elem = match &iterable_ty {
                    Type::Array(elem) => (**elem).clone(),
                    _ => Type::Int,
                };
                env.push(HashMap::from([(var.clone(), elem)]));
                let body = self.rewrite_stmts(body, env, captures);
                env.pop();
                Ok(Stmt::ForEach { var: var.clone(), iterable, body: body? })
            }
            Stmt::Break => Ok(Stmt::Break),
            Stmt::Continue => Ok(Stmt::Continue),
            Stmt::Match { scrutinee, arms } => {
                let (scrutinee, scrutinee_ty) =
                    self.rewrite_expr(scrutinee, env, captures)?;
                let mut out_arms = Vec::new();
                for arm in arms {
                    let bindings = self.pattern_bindings(&arm.pattern, &scrutinee_ty);
                    env.push(bindings.into_iter().collect());
                    let body = self.rewrite_stmts(&arm.body, env, captures);
                    env.pop();
                    out_arms.push(MatchArm { pattern: arm.pattern.clone(), body: body? });
                }
                Ok(Stmt::Match { scrutinee, arms: out_arms })
            }
            Stmt::Expr(expr) => {
                let (expr, _) = self.rewrite_expr(expr, env, captures)?;
                Ok(Stmt::Expr(expr))
            }
            Stmt::Block(block) => {
                Ok(Stmt::Block(self.rewrite_block(block, env, captures)?))
            }
        }
    }

    fn pattern_bindings(
        &self,
        pattern: &Pattern,
        scrutinee_ty: &Type,
    ) -> Vec<(String, Type)> {
        match pattern {
            Pattern::Wildcard => Vec::new(),
            Pattern::Variant { variant, bindings, .. } => {
                let fields = match scrutinee_ty {
                    Type::Enum(name, _) => self
                        .enum_defs
                        .get(name)
                        .and_then(|def| def.variant(variant))
                        .map(|v| v.fields.clone())
                        .unwrap_or_default(),
                    _ => Vec::new(),
                };
                bindings
                    .iter()
                    .cloned()
                    .zip(fields.into_iter().chain(std::iter::repeat(Type::Int)))
                    .filter(|(name, _)| name != "_")
                    .collect()
            }
        }
    }

    fn infer_type(&self, expr: &Expr, env: &Env) -> Type {
        match expr {
            Expr::Int(_) => Type::Int,
            Expr::Float(_) => Type::Float,
            Expr::Bool(_) => Type::Bool,
            Expr::Str(_) => Type::Str,
            Expr::Var(name) => {
                if let Some(ty) = env_lookup(env, name) {
                    ty
                } else if let Some((params, ret)) = self.fn_sigs.get(name) {
                    Type::Func(params.clone(), Box::new(ret.clone()))
                } else {
                    Type::Int
                }
            }
            Expr::Unary { op, expr } => {
                if *op == UnOp::Not {
                    Type::Bool
                } else {
                    self.infer_type(expr, env)
                }
            }
            Expr::Binary { op, left, .. } => {
                if op.is_comparison() || matches!(op, BinOp::And | BinOp::Or) {
                    Type::Bool
                } else {
                    self.infer_type(left, env)
                }
            }
            Expr::ArrayLit { elems, elem_type } => {
                let elem = elem_type.clone().unwrap_or_else(|| {
                    elems
                        .first()
                        .map(|e| self.infer_type(e, env))
                        .unwrap_or(Type::Int)
                });
                Type::Array(Box::new(elem))
            }
            Expr::Index { target, .. } => match self.infer_type(target, env) {
                Type::Array(elem) => *elem,
                _ => Type::Int,
            },
            Expr::Field { target, field } => match self.infer_type(target, env) {
                Type::Struct(name, _) => self
                    .struct_defs
                    .get(&name)
                    .and_then(|def| def.field_type(field).cloned())
                    .unwrap_or(Type::Int),
                _ => Type::Int,
            },
            Expr::StructLit { name, .. } => Type::Struct(name.clone(), Vec::new()),
            Expr::EnumLit { enum_name, .. } => Type::Enum(enum_name.clone(), Vec::new()),
            Expr::Lambda { params, return_type, .. } => Type::Func(
                params.iter().map(|(_, t)| t.clone()).collect(),
                Box::new(return_type.clone()),
            ),
            Expr::Call { name, args, .. } => {
                if let Some(Type::Func(_, ret)) = env_lookup(env, name) {
                    return *ret;
                }
                if is_builtin(name) {
                    let arg_types: Vec<Type> =
                        args.iter().map(|a| self.infer_type(a, env)).collect();
                    return match name.as_str() {
                        "len" => Type::Int,
                        "push" => Type::Void,
                        "pop" => match arg_types.first() {
                            Some(Type::Array(elem)) => (**elem).clone(),
                            _ => Type::Int,
                        },
                        "int" => Type::Int,
                        "float" => Type::Float,
                        _ => builtin_return_type(name, &arg_types),
                    };
                }
                self.fn_sigs
                    .get(name)
                    .map(|(_, ret)| ret.clone())
                    .unwrap_or(Type::Int)
            }
            Expr::CallExpr { callee, .. } => match self.infer_type(callee, env) {
                Type::Func(_, ret) => *ret,
                _ => Type::Int,
            },
            Expr::Match { arms, .. } => arms
                .first()
                .map(|arm| self.infer_type(&arm.expr, env))
                .unwrap_or(Type::Int),
        }
    }

    fn rewrite_expr(
        &mut self,
        expr: &Expr,
        env: &mut Env,
        captures: &HashMap<String, String>,
    ) -> Result<(Expr, Type)> {
        let ty = self.infer_type(expr, env);
        match expr {
            Expr::Int(v) => Ok((Expr::Int(*v), ty)),
            Expr::Float(v) => Ok((Expr::Float(*v), ty)),
            Expr::Bool(v) => Ok((Expr::Bool(*v), ty)),
            Expr::Str(s) => Ok((Expr::Str(s.clone()), ty)),
            Expr::Var(name) => {
                if env_lookup(env, name).is_some() {
                    // Captured variable read through the environment,
                    // unless shadowed by a local declaration. Locals
                    // declared in this body are in env too; captures
                    // were seeded into env by make_dispatch, so check
                    // the capture map only when the name is not a
                    // parameter/local of the innermost scopes. The
                    // dispatch seeds captures in the outermost scope.
                    if let Some(env_var) = captures.get(name) {
                        let shadowed = env
                            .iter()
                            .skip(1)
                            .any(|scope| scope.contains_key(name));
                        if !shadowed {
                            return Ok((
                                Expr::Field {
                                    target: Box::new(Expr::Var(env_var.clone())),
                                    field: name.clone(),
                                },
                                ty,
                            ));
                        }
                    }
                    return Ok((Expr::Var(name.clone()), ty));
                }
                if let Some((params, ret)) = self.fn_sigs.get(name).cloned() {
                    // Named function as a closure value.
                    let params: Vec<Type> =
                        params.iter().map(|p| self.rewrite_type(p)).collect();
                    let ret = self.rewrite_type(&ret);
                    let sig_id = self.sig_id(&params, &ret);
                    let variant_id = match self.sigs[sig_id]
                        .variants
                        .iter()
                        .position(|v| matches!(v, ClosureVariant::FunctionRef(n) if n == name))
                    {
                        Some(id) => id,
                        None => {
                            self.sigs[sig_id]
                                .variants
                                .push(ClosureVariant::FunctionRef(name.clone()));
                            self.sigs[sig_id].variants.len() - 1
                        }
                    };
                    return Ok((
                        Expr::EnumLit {
                            enum_name: format!("Closure{sig_id}"),
                            type_args: Vec::new(),
                            variant: format!("V{variant_id}"),
                            args: Vec::new(),
                        },
                        Type::Func(params, Box::new(ret)),
                    ));
                }
                Ok((Expr::Var(name.clone()), ty))
            }
            Expr::Unary { op, expr } => {
                let (expr, _) = self.rewrite_expr(expr, env, captures)?;
                Ok((Expr::Unary { op: *op, expr: Box::new(expr) }, ty))
            }
            Expr::Binary { op, left, right } => {
                let (left, _) = self.rewrite_expr(left, env, captures)?;
                let (right, _) = self.rewrite_expr(right, env, captures)?;
                Ok((
                    Expr::Binary { op: *op, left: Box::new(left), right: Box::new(right) },
                    ty,
                ))
            }
            Expr::ArrayLit { elems, elem_type } => {
                let mut out = Vec::new();
                for elem in elems {
                    let (elem, _) = self.rewrite_expr(elem, env, captures)?;
                    out.push(elem);
                }
                Ok((
                    Expr::ArrayLit {
                        elems: out,
                        elem_type: elem_type.as_ref().map(|t| self.rewrite_type(t)),
                    },
                    ty,
                ))
            }
            Expr::Index { target, index } => {
                let (target, _) = self.rewrite_expr(target, env, captures)?;
                let (index, _) = self.rewrite_expr(index, env, captures)?;
                Ok((
                    Expr::Index { target: Box::new(target), index: Box::new(index) },
                    ty,
                ))
            }
            Expr::Field { target, field } => {
                let (target, _) = self.rewrite_expr(target, env, captures)?;
                Ok((
                    Expr::Field { target: Box::new(target), field: field.clone() },
                    ty,
                ))
            }
            Expr::StructLit { name, fields, .. } => {
                let mut out_fields = Vec::new();
                for (field, value) in fields {
                    let (value, _) = self.rewrite_expr(value, env, captures)?;
                    out_fields.push((field.clone(), value));
                }
                Ok((
                    Expr::StructLit {
                        name: name.clone(),
                        type_args: Vec::new(),
                        fields: out_fields,
                    },
                    ty,
                ))
            }
            Expr::EnumLit { enum_name, variant, args, .. } => {
                let mut out_args = Vec::new();
                for arg in args {
                    let (arg, _) = self.rewrite_expr(arg, env, captures)?;
                    out_args.push(arg);
                }
                Ok((
                    Expr::EnumLit {
                        enum_name: enum_name.clone(),
                        type_args: Vec::new(),
                        variant: variant.clone(),
                        args: out_args,
                    },
                    ty,
                ))
            }
            Expr::Match { scrutinee, arms } => {
                let (scrutinee, scrutinee_ty) =
                    self.rewrite_expr(scrutinee, env, captures)?;
                let mut out_arms = Vec::new();
                for arm in arms {
                    let bindings = self.pattern_bindings(&arm.pattern, &scrutinee_ty);
                    env.push(bindings.into_iter().collect());
                    let rewritten = self.rewrite_expr(&arm.expr, env, captures);
                    env.pop();
                    let (arm_expr, _) = rewritten?;
                    out_arms.push(MatchExprArm {
                        pattern: arm.pattern.clone(),
                        expr: arm_expr,
                    });
                }
                Ok((Expr::Match { scrutinee: Box::new(scrutinee), arms: out_arms }, ty))
            }
            Expr::Lambda { params, return_type, body } => {
                let free = free_vars(body, params);
                let mut capture_list: Vec<(String, Type)> = Vec::new();
                for name in &free {
                    if let Some(capture_ty) = env_lookup(env, name) {
                        capture_list.push((name.clone(), capture_ty));
                    }
                }
                let concrete_params: Vec<(String, Type)> = params
                    .iter()
                    .map(|(name, ty)| (name.clone(), self.rewrite_type(ty)))
                    .collect();
                let concrete_ret = self.rewrite_type(return_type);
                let sig_id = self.sig_id(
                    &concrete_params.iter().map(|(_, t)| t.clone()).collect::<Vec<_>>(),
                    &concrete_ret,
                );
                let variant = ClosureVariant::Lambda {
                    params: params.clone(),
                    body: body.clone(),
                    captures: capture_list.clone(),
                };
                // Identical lambda sites share a variant (capture
                // values travel in the environment struct), which
                // also keeps dispatch regeneration stable.
                let variant_id = match self.sigs[sig_id]
                    .variants
                    .iter()
                    .position(|v| *v == variant)
                {
                    Some(id) => id,
                    None => {
                        self.sigs[sig_id].variants.push(variant);
                        self.sigs[sig_id].variants.len() - 1
                    }
                };
                let args = if capture_list.is_empty() {
                    Vec::new()
                } else {
                    let mut fields = Vec::new();
                    for (capture_name, _) in &capture_list {
                        // Read the captured value in the current context
                        // (which may itself be through an environment).
                        let (value, _) =
                            self.rewrite_expr(&Expr::Var(capture_name.clone()), env, captures)?;
                        fields.push((capture_name.clone(), value));
                    }
                    vec![Expr::StructLit {
                        name: format!("ClosureEnv{sig_id}_{variant_id}"),
                        type_args: Vec::new(),
                        fields,
                    }]
                };
                Ok((
                    Expr::EnumLit {
                        enum_name: format!("Closure{sig_id}"),
                        type_args: Vec::new(),
                        variant: format!("V{variant_id}"),
                        args,
                    },
                    ty,
                ))
            }
            Expr::CallExpr { callee, args } => {
                let callee_ty = self.infer_type(callee, env);
                let (callee, _) = self.rewrite_expr(callee, env, captures)?;
                let mut out_args = vec![callee];
                for arg in args {
                    let (arg, _) = self.rewrite_expr(arg, env, captures)?;
                    out_args.push(arg);
                }
                match callee_ty {
                    Type::Func(params, ret) => {
                        let params: Vec<Type> =
                            params.iter().map(|p| self.rewrite_type(p)).collect();
                        let ret = self.rewrite_type(&ret);
                        let sig_id = self.sig_id(&params, &ret);
                        Ok((
                            Expr::Call {
                                name: format!("__closure_call_{sig_id}"),
                                type_args: Vec::new(),
                                args: out_args,
                            },
                            ty,
                        ))
                    }
                    _ => Err(CompileError::new(format!(
                        "cannot call a value of type {callee_ty}"
                    ))),
                }
            }
            Expr::Call { name, args, .. } => {
                if let Some(Type::Func(params, ret)) = env_lookup(env, name) {
                    // Call through a closure variable.
                    let (callee, _) =
                        self.rewrite_expr(&Expr::Var(name.clone()), env, captures)?;
                    let mut out_args = vec![callee];
                    for arg in args {
                        let (arg, _) = self.rewrite_expr(arg, env, captures)?;
                        out_args.push(arg);
                    }
                    let params: Vec<Type> =
                        params.iter().map(|p| self.rewrite_type(p)).collect();
                    let ret = self.rewrite_type(&ret);
                    let sig_id = self.sig_id(&params, &ret);
                    return Ok((
                        Expr::Call {
                            name: format!("__closure_call_{sig_id}"),
                            type_args: Vec::new(),
                            args: out_args,
                        },
                        ty,
                    ));
                }
                let mut out_args = Vec::new();
                for arg in args {
                    let (arg, _) = self.rewrite_expr(arg, env, captures)?;
                    out_args.push(arg);
                }
                Ok((
                    Expr::Call {
                        name: name.clone(),
                        type_args: Vec::new(),
                        args: out_args,
                    },
                    ty,
                ))
            }
        }
    }

    fn make_dispatch(&mut self, sig_id: usize) -> Result<Function> {
        let params = self.sigs[sig_id].params.clone();
        let return_type = self.sigs[sig_id].return_type.clone();
        let variants = self.sigs[sig_id].variants.clone();
        let mut dispatch_params: Vec<(String, Type)> =
            vec![("__closure".to_string(), Type::Enum(format!("Closure{sig_id}"), Vec::new()))];
        for (i, param) in params.iter().enumerate() {
            dispatch_params.push((format!("__arg{i}"), param.clone()));
        }
        let mut arms = Vec::new();
        if variants.is_empty() {
            // Function type used but no closure ever created: the
            // dispatch is unreachable; loop forever after a return
            // of a default value for the checker.
            let mut body = vec![Stmt::While {
                cond: Expr::Bool(true),
                body: Vec::new(),
            }];
            if return_type != Type::Void {
                body.push(Stmt::Return(Some(self.default_expr(&return_type))));
            }
            arms.push(MatchArm {
                pattern: Pattern::Variant {
                    enum_name: format!("Closure{sig_id}"),
                    variant: "V0".to_string(),
                    bindings: Vec::new(),
                },
                body,
            });
        }
        for (variant_id, variant) in variants.iter().enumerate() {
            match variant {
                ClosureVariant::FunctionRef(name) => {
                    let args: Vec<Expr> = (0..params.len())
                        .map(|i| Expr::Var(format!("__arg{i}")))
                        .collect();
                    let call = Expr::Call {
                        name: name.clone(),
                        type_args: Vec::new(),
                        args,
                    };
                    let body = if return_type == Type::Void {
                        vec![Stmt::Expr(call)]
                    } else {
                        vec![Stmt::Return(Some(call))]
                    };
                    arms.push(MatchArm {
                        pattern: Pattern::Variant {
                            enum_name: format!("Closure{sig_id}"),
                            variant: format!("V{variant_id}"),
                            bindings: Vec::new(),
                        },
                        body,
                    });
                }
                ClosureVariant::Lambda { params: lambda_params, body, captures, .. } => {
                    let env_var = "__env".to_string();
                    let mut env: Env = vec![HashMap::new()];
                    let mut capture_map: HashMap<String, String> = HashMap::new();
                    for (capture_name, capture_ty) in captures {
                        env[0].insert(capture_name.clone(), capture_ty.clone());
                        capture_map.insert(capture_name.clone(), env_var.clone());
                    }
                    env.push(HashMap::new());
                    // Bind lambda parameters to dispatch arguments.
                    let mut prelude = Vec::new();
                    for (i, (param_name, param_ty)) in lambda_params.iter().enumerate() {
                        env.last_mut()
                            .unwrap()
                            .insert(param_name.clone(), param_ty.clone());
                        prelude.push(Stmt::Let {
                            name: param_name.clone(),
                            mutable: false,
                            ty: Some(self.rewrite_type(param_ty)),
                            init: Expr::Var(format!("__arg{i}")),
                        });
                    }
                    let mut rewritten = self.rewrite_stmts(body, &mut env, &capture_map)?;
                    prelude.append(&mut rewritten);
                    let bindings = if captures.is_empty() {
                        Vec::new()
                    } else {
                        vec![env_var]
                    };
                    arms.push(MatchArm {
                        pattern: Pattern::Variant {
                            enum_name: format!("Closure{sig_id}"),
                            variant: format!("V{variant_id}"),
                            bindings,
                        },
                        body: prelude,
                    });
                }
            }
        }
        Ok(Function {
            name: format!("__closure_call_{sig_id}"),
            public: false,
            type_params: Vec::new(),
            params: dispatch_params,
            return_type,
            body: vec![Stmt::Match {
                scrutinee: Expr::Var("__closure".to_string()),
                arms,
            }],
        })
    }

    fn default_expr(&self, ty: &Type) -> Expr {
        match ty {
            Type::Int => Expr::Int(0),
            Type::Float => Expr::Float(0.0),
            Type::Bool => Expr::Bool(false),
            Type::Str => Expr::Str(String::new()),
            Type::Array(elem) => Expr::ArrayLit {
                elems: Vec::new(),
                elem_type: Some((**elem).clone()),
            },
            Type::Struct(name, _) => {
                let fields = self
                    .struct_defs
                    .get(name)
                    .map(|def| {
                        def.fields
                            .iter()
                            .map(|(field, field_ty)| {
                                (field.clone(), self.default_expr(field_ty))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                Expr::StructLit { name: name.clone(), type_args: Vec::new(), fields }
            }
            Type::Enum(name, _) => {
                let (variant, args) = self
                    .enum_defs
                    .get(name)
                    .and_then(|def| def.variants.first())
                    .map(|v| {
                        (
                            v.name.clone(),
                            v.fields.iter().map(|t| self.default_expr(t)).collect(),
                        )
                    })
                    .unwrap_or_else(|| ("V0".to_string(), Vec::new()));
                Expr::EnumLit {
                    enum_name: name.clone(),
                    type_args: Vec::new(),
                    variant,
                    args,
                }
            }
            _ => Expr::Int(0),
        }
    }
}

/// Free variables of a lambda body, in first-use order.
fn free_vars(body: &[Stmt], params: &[(String, Type)]) -> Vec<String> {
    let mut bound: Vec<HashSet<String>> =
        vec![params.iter().map(|(name, _)| name.clone()).collect()];
    let mut free: Vec<String> = Vec::new();
    fn note(name: &str, bound: &[HashSet<String>], free: &mut Vec<String>) {
        if !bound.iter().rev().any(|scope| scope.contains(name))
            && !free.iter().any(|n| n == name)
        {
            free.push(name.to_string());
        }
    }
    fn walk_expr(e: &Expr, bound: &mut Vec<HashSet<String>>, free: &mut Vec<String>) {
        match e {
            Expr::Var(name) => note(name, bound, free),
            Expr::Unary { expr, .. } => walk_expr(expr, bound, free),
            Expr::Binary { left, right, .. } => {
                walk_expr(left, bound, free);
                walk_expr(right, bound, free);
            }
            Expr::Call { name, args, .. } => {
                note(name, bound, free);
                for arg in args {
                    walk_expr(arg, bound, free);
                }
            }
            Expr::CallExpr { callee, args } => {
                walk_expr(callee, bound, free);
                for arg in args {
                    walk_expr(arg, bound, free);
                }
            }
            Expr::Lambda { params, body, .. } => {
                bound.push(params.iter().map(|(n, _)| n.clone()).collect());
                walk_stmts(body, bound, free);
                bound.pop();
            }
            Expr::ArrayLit { elems, .. } => {
                for elem in elems {
                    walk_expr(elem, bound, free);
                }
            }
            Expr::Index { target, index } => {
                walk_expr(target, bound, free);
                walk_expr(index, bound, free);
            }
            Expr::Field { target, .. } => walk_expr(target, bound, free),
            Expr::StructLit { fields, .. } => {
                for (_, value) in fields {
                    walk_expr(value, bound, free);
                }
            }
            Expr::EnumLit { args, .. } => {
                for arg in args {
                    walk_expr(arg, bound, free);
                }
            }
            Expr::Match { scrutinee, arms } => {
                walk_expr(scrutinee, bound, free);
                for arm in arms {
                    let bindings = match &arm.pattern {
                        Pattern::Variant { bindings, .. } => {
                            bindings.iter().cloned().collect()
                        }
                        Pattern::Wildcard => HashSet::new(),
                    };
                    bound.push(bindings);
                    walk_expr(&arm.expr, bound, free);
                    bound.pop();
                }
            }
            _ => {}
        }
    }
    fn walk_stmts(list: &[Stmt], bound: &mut Vec<HashSet<String>>, free: &mut Vec<String>) {
        for stmt in list {
            match stmt {
                Stmt::Let { name, init, .. } => {
                    walk_expr(init, bound, free);
                    bound.last_mut().unwrap().insert(name.clone());
                }
                Stmt::Assign { name, expr: value } => {
                    note(name, bound, free);
                    walk_expr(value, bound, free);
                }
                Stmt::IndexAssign { target, index, expr: value } => {
                    walk_expr(target, bound, free);
                    walk_expr(index, bound, free);
                    walk_expr(value, bound, free);
                }
                Stmt::FieldAssign { target, expr: value, .. } => {
                    walk_expr(target, bound, free);
                    walk_expr(value, bound, free);
                }
                Stmt::Print(e) | Stmt::Expr(e) | Stmt::Return(Some(e)) => {
                    walk_expr(e, bound, free)
                }
                Stmt::If { cond, then_block, else_block } => {
                    walk_expr(cond, bound, free);
                    bound.push(HashSet::new());
                    walk_stmts(then_block, bound, free);
                    bound.pop();
                    if let Some(else_block) = else_block {
                        bound.push(HashSet::new());
                        walk_stmts(else_block, bound, free);
                        bound.pop();
                    }
                }
                Stmt::While { cond, body } => {
                    walk_expr(cond, bound, free);
                    bound.push(HashSet::new());
                    walk_stmts(body, bound, free);
                    bound.pop();
                }
                Stmt::For { var, start, end, body } => {
                    walk_expr(start, bound, free);
                    walk_expr(end, bound, free);
                    bound.push(HashSet::from([var.clone()]));
                    walk_stmts(body, bound, free);
                    bound.pop();
                }
                Stmt::ForEach { var, iterable, body } => {
                    walk_expr(iterable, bound, free);
                    bound.push(HashSet::from([var.clone()]));
                    walk_stmts(body, bound, free);
                    bound.pop();
                }
                Stmt::Match { scrutinee, arms } => {
                    walk_expr(scrutinee, bound, free);
                    for arm in arms {
                        let bindings = match &arm.pattern {
                            Pattern::Variant { bindings, .. } => {
                                bindings.iter().cloned().collect()
                            }
                            Pattern::Wildcard => HashSet::new(),
                        };
                        bound.push(bindings);
                        walk_stmts(&arm.body, bound, free);
                        bound.pop();
                    }
                }
                Stmt::Block(block) => {
                    bound.push(HashSet::new());
                    walk_stmts(block, bound, free);
                    bound.pop();
                }
                _ => {}
            }
        }
    }
    walk_stmts(body, &mut bound, &mut free);
    free
}
