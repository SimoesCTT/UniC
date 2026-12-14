use crate::ast::*;
use crate::error::{CompileError, Result};
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct Signature {
    pub params: Vec<Type>,
    pub return_type: Type,
}

/// Everything the checker and back ends need to know about a program's
/// declarations: function signatures and struct definitions.
#[derive(Clone, Debug, Default)]
pub struct Signatures {
    pub functions: HashMap<String, Signature>,
    pub structs: HashMap<String, StructDef>,
    pub enums: HashMap<String, EnumDef>,
}

impl Signatures {
    pub fn struct_def(&self, name: &str) -> Option<&StructDef> {
        self.structs.get(name)
    }
    pub fn enum_def(&self, name: &str) -> Option<&EnumDef> {
        self.enums.get(name)
    }
}

pub fn is_builtin(name: &str) -> bool {
    matches!(
        name,
        "len" | "int" | "float" | "push" | "pop"
            | "args" | "read_line" | "read_file" | "write_file" | "exit"
            | "parse_int" | "parse_float" | "to_string"
            | "substr" | "char_at" | "char_code" | "from_char_code"
            | "sqrt" | "pow" | "floor" | "ceil"
    )
}

/// Fixed signature of a stdlib primitive builtin, if it has one.
/// (`len`/`push`/`pop`/`int`/`float`/`to_string` are polymorphic and
/// handled specially in call_type.)
pub fn builtin_signature(name: &str) -> Option<(Vec<Type>, Type)> {
    let sig = match name {
        "args" => (vec![], Type::Array(Box::new(Type::Str))),
        "read_line" => (vec![], Type::Str),
        "read_file" => (vec![Type::Str], Type::Str),
        "write_file" => (vec![Type::Str, Type::Str], Type::Void),
        "exit" => (vec![Type::Int], Type::Void),
        "parse_int" => (vec![Type::Str], Type::Int),
        "parse_float" => (vec![Type::Str], Type::Float),
        "substr" => (vec![Type::Str, Type::Int, Type::Int], Type::Str),
        "char_at" => (vec![Type::Str, Type::Int], Type::Str),
        "char_code" => (vec![Type::Str, Type::Int], Type::Int),
        "from_char_code" => (vec![Type::Int], Type::Str),
        "sqrt" | "floor" | "ceil" => (vec![Type::Float], Type::Float),
        "pow" => (vec![Type::Float, Type::Float], Type::Float),
        _ => return None,
    };
    Some(sig)
}

fn validate_type(ty: &Type, sigs: &Signatures, context: &str) -> Result<()> {
    match ty {
        Type::Array(elem) => {
            if **elem == Type::Void {
                return Err(CompileError::new(format!(
                    "{context}: array element type cannot be void"
                )));
            }
            validate_type(elem, sigs, context)
        }
        Type::Struct(name, args) => {
            let def = sigs.structs.get(name).ok_or_else(|| {
                CompileError::new(format!("{context}: unknown type `{name}`"))
            })?;
            if args.len() != def.type_params.len() {
                return Err(CompileError::new(format!(
                    "{context}: struct `{name}` takes {} type argument(s), got {}",
                    def.type_params.len(),
                    args.len()
                )));
            }
            for arg in args {
                validate_type(arg, sigs, context)?;
            }
            Ok(())
        }
        Type::Enum(name, args) => {
            let def = sigs.enums.get(name).ok_or_else(|| {
                CompileError::new(format!("{context}: unknown type `{name}`"))
            })?;
            if args.len() != def.type_params.len() {
                return Err(CompileError::new(format!(
                    "{context}: enum `{name}` takes {} type argument(s), got {}",
                    def.type_params.len(),
                    args.len()
                )));
            }
            for arg in args {
                validate_type(arg, sigs, context)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn check_type_params(kind: &str, name: &str, type_params: &[String]) -> Result<()> {
    let mut seen = std::collections::HashSet::new();
    for param in type_params {
        if !seen.insert(param.clone()) {
            return Err(CompileError::new(format!(
                "duplicate type parameter `{param}` in {kind} `{name}`"
            )));
        }
    }
    Ok(())
}

pub fn signatures(program: &Program) -> Result<Signatures> {
    let mut sigs = Signatures::default();
    for st in &program.structs {
        check_type_params("struct", &st.name, &st.type_params)?;
        if sigs.structs.contains_key(&st.name) {
            return Err(CompileError::new(format!("duplicate struct `{}`", st.name)));
        }
        let mut seen = std::collections::HashSet::new();
        for (field, _) in &st.fields {
            if !seen.insert(field.clone()) {
                return Err(CompileError::new(format!(
                    "duplicate field `{field}` in struct `{}`",
                    st.name
                )));
            }
        }
        sigs.structs.insert(st.name.clone(), st.clone());
    }
    for en in &program.enums {
        check_type_params("enum", &en.name, &en.type_params)?;
        if sigs.structs.contains_key(&en.name) || sigs.enums.contains_key(&en.name) {
            return Err(CompileError::new(format!("duplicate type `{}`", en.name)));
        }
        let mut seen = std::collections::HashSet::new();
        for variant in &en.variants {
            if !seen.insert(variant.name.clone()) {
                return Err(CompileError::new(format!(
                    "duplicate variant `{}` in enum `{}`",
                    variant.name, en.name
                )));
            }
        }
        sigs.enums.insert(en.name.clone(), en.clone());
    }
    // Validate field types after collecting every type name, so
    // recursive types like `struct Tree { children: Tree[] }` and
    // `enum List { Nil, Cons(int, List) }` work.
    for en in &program.enums {
        for variant in &en.variants {
            for ty in &variant.fields {
                if *ty == Type::Void {
                    return Err(CompileError::new(format!(
                        "variant `{}::{}` cannot have a void payload",
                        en.name, variant.name
                    )));
                }
                validate_type(ty, &sigs, &format!("enum `{}`", en.name))?;
            }
        }
    }
    for st in &program.structs {
        for (field, ty) in &st.fields {
            if *ty == Type::Void {
                return Err(CompileError::new(format!(
                    "field `{field}` of struct `{}` cannot have type void",
                    st.name
                )));
            }
            validate_type(ty, &sigs, &format!("struct `{}`", st.name))?;
        }
    }
    for f in &program.functions {
        check_type_params("function", &f.name, &f.type_params)?;
        if is_builtin(&f.name) {
            return Err(CompileError::new(format!(
                "`{}` is a built-in function and cannot be redefined",
                f.name
            )));
        }
        if sigs.functions.contains_key(&f.name) {
            return Err(CompileError::new(format!("duplicate function `{}`", f.name)));
        }
        let mut seen = std::collections::HashSet::new();
        for (pname, pty) in &f.params {
            if !seen.insert(pname.clone()) {
                return Err(CompileError::new(format!(
                    "duplicate parameter `{pname}` in function `{}`",
                    f.name
                )));
            }
            if *pty == Type::Void {
                return Err(CompileError::new(format!(
                    "parameter `{pname}` of `{}` cannot have type void",
                    f.name
                )));
            }
            validate_type(pty, &sigs, &format!("function `{}`", f.name))?;
        }
        validate_type(&f.return_type, &sigs, &format!("function `{}`", f.name))?;
        sigs.functions.insert(
            f.name.clone(),
            Signature {
                params: f.params.iter().map(|(_, t)| t.clone()).collect(),
                return_type: f.return_type.clone(),
            },
        );
    }
    Ok(sigs)
}

pub fn require_main(program: &Program) -> Result<&Function> {
    match program.function("main") {
        None => Err(CompileError::new(
            "program has no `main` function (expected `fn main() -> int` or `fn main()`)",
        )),
        Some(main) => {
            if !main.params.is_empty() {
                return Err(CompileError::new("`main` must take no parameters"));
            }
            if main.return_type != Type::Int && main.return_type != Type::Void {
                return Err(CompileError::new("`main` must return int or void"));
            }
            Ok(main)
        }
    }
}

/// Validate a match pattern against the scrutinee type, returning the
/// bindings it introduces (name, type), excluding `_`.
pub fn validate_pattern(
    pattern: &Pattern,
    scrutinee_ty: &Type,
    sigs: &Signatures,
) -> Result<Vec<(String, Type)>> {
    match pattern {
        Pattern::Wildcard => Ok(Vec::new()),
        Pattern::Variant { enum_name, variant, bindings } => {
            let expected = Type::Enum(enum_name.clone(), Vec::new());
            if *scrutinee_ty != expected {
                return Err(CompileError::new(format!(
                    "pattern `{enum_name}::{variant}` does not match scrutinee of type {scrutinee_ty}"
                )));
            }
            let def = sigs.enum_def(enum_name).ok_or_else(|| {
                CompileError::new(format!("unknown enum `{enum_name}`"))
            })?;
            let variant_def = def.variant(variant).ok_or_else(|| {
                CompileError::new(format!("enum `{enum_name}` has no variant `{variant}`"))
            })?;
            if bindings.len() != variant_def.fields.len() {
                return Err(CompileError::new(format!(
                    "pattern `{enum_name}::{variant}` binds {} value(s), but the variant has {} field(s)",
                    bindings.len(),
                    variant_def.fields.len()
                )));
            }
            let mut seen = std::collections::HashSet::new();
            let mut result = Vec::new();
            for (binding, ty) in bindings.iter().zip(variant_def.fields.iter()) {
                if binding == "_" {
                    continue;
                }
                if !seen.insert(binding.clone()) {
                    return Err(CompileError::new(format!(
                        "duplicate binding `{binding}` in pattern `{enum_name}::{variant}`"
                    )));
                }
                result.push((binding.clone(), ty.clone()));
            }
            Ok(result)
        }
    }
}

/// Check match arms cover every variant (or have a wildcard), with no
/// duplicate or unreachable arms.
pub fn check_exhaustive(
    patterns: &[&Pattern],
    scrutinee_ty: &Type,
    sigs: &Signatures,
) -> Result<()> {
    let enum_name = match scrutinee_ty {
        Type::Enum(name, _) => name.clone(),
        other => {
            return Err(CompileError::new(format!(
                "match scrutinee must be an enum, got {other}"
            )))
        }
    };
    let def = sigs
        .enum_def(&enum_name)
        .ok_or_else(|| CompileError::new(format!("unknown enum `{enum_name}`")))?;
    let mut covered = std::collections::HashSet::new();
    let mut has_wildcard = false;
    for pattern in patterns {
        if has_wildcard {
            return Err(CompileError::new(
                "unreachable match arm after `_` wildcard",
            ));
        }
        match pattern {
            Pattern::Wildcard => has_wildcard = true,
            Pattern::Variant { variant, .. } => {
                if !covered.insert(variant.clone()) {
                    return Err(CompileError::new(format!(
                        "duplicate match arm for `{enum_name}::{variant}`"
                    )));
                }
            }
        }
    }
    if !has_wildcard {
        for variant in &def.variants {
            if !covered.contains(&variant.name) {
                return Err(CompileError::new(format!(
                    "non-exhaustive match: missing arm for `{enum_name}::{}` (or add `_`)",
                    variant.name
                )));
            }
        }
    }
    Ok(())
}

/// Infer the type of an expression in an already-checked program.
/// `lookup` resolves variable names in the caller's current scope;
/// every back end reuses this so type rules live in exactly one place.
pub fn expr_type(
    expr: &Expr,
    sigs: &Signatures,
    lookup: &dyn Fn(&str) -> Option<Type>,
) -> Result<Type> {
    match expr {
        Expr::Int(_) => Ok(Type::Int),
        Expr::Float(_) => Ok(Type::Float),
        Expr::Bool(_) => Ok(Type::Bool),
        Expr::Str(_) => Ok(Type::Str),
        Expr::Var(name) => lookup(name)
            .ok_or_else(|| CompileError::new(format!("undefined variable `{name}`"))),
        Expr::Unary { op, expr } => {
            let t = expr_type(expr, sigs, lookup)?;
            match op {
                UnOp::Neg => {
                    if t.is_numeric() {
                        Ok(t)
                    } else {
                        Err(CompileError::new(format!("cannot apply `-` to {t}")))
                    }
                }
                UnOp::Not => {
                    if t == Type::Bool {
                        Ok(Type::Bool)
                    } else {
                        Err(CompileError::new(format!("cannot apply `!` to {t}, expected bool")))
                    }
                }
            }
        }
        Expr::Binary { op, left, right } => {
            let lt = expr_type(left, sigs, lookup)?;
            let rt = expr_type(right, sigs, lookup)?;
            binary_type(*op, &lt, &rt)
        }
        Expr::ArrayLit { elems, elem_type } => {
            if let Some(elem) = elem_type {
                return Ok(Type::Array(Box::new(elem.clone())));
            }
            if elems.is_empty() {
                return Err(CompileError::new(
                    "cannot infer the element type of an empty array `[]`; \
                     annotate it, e.g. `let a: int[] = [];`",
                ));
            }
            let elem = expr_type(&elems[0], sigs, lookup)?;
            Ok(Type::Array(Box::new(elem)))
        }
        Expr::Index { target, index } => {
            let target_ty = expr_type(target, sigs, lookup)?;
            let index_ty = expr_type(index, sigs, lookup)?;
            if index_ty != Type::Int {
                return Err(CompileError::new(format!(
                    "array index must be int, got {index_ty}"
                )));
            }
            match target_ty {
                Type::Array(elem) => Ok(*elem),
                other => Err(CompileError::new(format!("cannot index {other}"))),
            }
        }
        Expr::Field { target, field } => {
            let target_ty = expr_type(target, sigs, lookup)?;
            match &target_ty {
                Type::Struct(name, _) => {
                    let def = sigs.struct_def(name).ok_or_else(|| {
                        CompileError::new(format!("unknown struct `{name}`"))
                    })?;
                    def.field_type(field).cloned().ok_or_else(|| {
                        CompileError::new(format!("struct `{name}` has no field `{field}`"))
                    })
                }
                other => Err(CompileError::new(format!(
                    "cannot access field `{field}` on {other}"
                ))),
            }
        }
        Expr::StructLit { name, .. } => {
            if sigs.struct_def(name).is_none() {
                return Err(CompileError::new(format!("unknown struct `{name}`")));
            }
            Ok(Type::Struct(name.clone(), Vec::new()))
        }
        Expr::EnumLit { enum_name, variant, args, .. } => {
            let def = sigs.enum_def(enum_name).ok_or_else(|| {
                CompileError::new(format!("unknown enum `{enum_name}`"))
            })?;
            let variant_def = def.variant(variant).ok_or_else(|| {
                CompileError::new(format!("enum `{enum_name}` has no variant `{variant}`"))
            })?;
            if args.len() != variant_def.fields.len() {
                return Err(CompileError::new(format!(
                    "`{enum_name}::{variant}` takes {} argument(s), got {}",
                    variant_def.fields.len(),
                    args.len()
                )));
            }
            for (i, (arg, expected)) in args.iter().zip(variant_def.fields.iter()).enumerate() {
                let actual = expr_type(arg, sigs, lookup)?;
                if actual != *expected {
                    return Err(CompileError::new(format!(
                        "argument {} of `{enum_name}::{variant}`: expected {expected}, got {actual}",
                        i + 1
                    )));
                }
            }
            Ok(Type::Enum(enum_name.clone(), Vec::new()))
        }
        Expr::Match { scrutinee, arms } => {
            let scrutinee_ty = expr_type(scrutinee, sigs, lookup)?;
            let patterns: Vec<&Pattern> = arms.iter().map(|arm| &arm.pattern).collect();
            check_exhaustive(&patterns, &scrutinee_ty, sigs)?;
            let mut result_ty: Option<Type> = None;
            for arm in arms {
                let bindings = validate_pattern(&arm.pattern, &scrutinee_ty, sigs)?;
                let arm_ty = expr_type(&arm.expr, sigs, &|name| {
                    for (binding, ty) in bindings.iter().rev() {
                        if binding == name {
                            return Some(ty.clone());
                        }
                    }
                    lookup(name)
                })?;
                match &result_ty {
                    None => result_ty = Some(arm_ty),
                    Some(expected) => {
                        if arm_ty != *expected {
                            return Err(CompileError::new(format!(
                                "match arms must all have the same type: expected {expected}, got {arm_ty}"
                            )));
                        }
                    }
                }
            }
            Ok(result_ty.expect("match has arms"))
        }
        Expr::Lambda { params, return_type, .. } => Ok(Type::Func(
            params.iter().map(|(_, t)| t.clone()).collect(),
            Box::new(return_type.clone()),
        )),
        Expr::CallExpr { callee, args } => {
            match expr_type(callee, sigs, lookup)? {
                Type::Func(params, ret) => {
                    if args.len() != params.len() {
                        return Err(CompileError::new(format!(
                            "closure takes {} argument(s), got {}",
                            params.len(),
                            args.len()
                        )));
                    }
                    for (arg, expected) in args.iter().zip(params.iter()) {
                        let actual = expr_type(arg, sigs, lookup)?;
                        if actual != *expected {
                            return Err(CompileError::new(format!(
                                "closure argument: expected {expected}, got {actual}"
                            )));
                        }
                    }
                    Ok(*ret)
                }
                other => Err(CompileError::new(format!("{other} is not callable"))),
            }
        }
        Expr::Call { name, args, .. } => call_type(name, args, sigs, lookup),
    }
}

fn call_type(
    name: &str,
    args: &[Expr],
    sigs: &Signatures,
    lookup: &dyn Fn(&str) -> Option<Type>,
) -> Result<Type> {
    match name {
        "len" => {
            if args.len() != 1 {
                return Err(CompileError::new("`len` takes exactly 1 argument"));
            }
            let t = expr_type(&args[0], sigs, lookup)?;
            if t != Type::Str && !matches!(t, Type::Array(_)) {
                return Err(CompileError::new(format!(
                    "`len` expects string or an array, got {t}"
                )));
            }
            return Ok(Type::Int);
        }
        "push" => {
            if args.len() != 2 {
                return Err(CompileError::new("`push` takes exactly 2 arguments"));
            }
            let array_ty = expr_type(&args[0], sigs, lookup)?;
            let elem = match &array_ty {
                Type::Array(elem) => (**elem).clone(),
                other => {
                    return Err(CompileError::new(format!(
                        "`push` expects an array as its first argument, got {other}"
                    )))
                }
            };
            let value_ty = expr_type(&args[1], sigs, lookup)?;
            if value_ty != elem {
                return Err(CompileError::new(format!(
                    "`push` value must be {elem}, got {value_ty}"
                )));
            }
            return Ok(Type::Void);
        }
        "pop" => {
            if args.len() != 1 {
                return Err(CompileError::new("`pop` takes exactly 1 argument"));
            }
            let array_ty = expr_type(&args[0], sigs, lookup)?;
            return match array_ty {
                Type::Array(elem) => Ok(*elem),
                other => Err(CompileError::new(format!(
                    "`pop` expects an array, got {other}"
                ))),
            };
        }
        "int" | "float" => {
            if args.len() != 1 {
                return Err(CompileError::new(format!("`{name}` takes exactly 1 argument")));
            }
            let t = expr_type(&args[0], sigs, lookup)?;
            if !t.is_numeric() {
                return Err(CompileError::new(format!(
                    "`{name}` expects int or float, got {t}"
                )));
            }
            return Ok(if name == "int" { Type::Int } else { Type::Float });
        }
        "to_string" => {
            if args.len() != 1 {
                return Err(CompileError::new("`to_string` takes exactly 1 argument"));
            }
            let t = expr_type(&args[0], sigs, lookup)?;
            if !matches!(t, Type::Int | Type::Float | Type::Bool | Type::Str) {
                return Err(CompileError::new(format!(
                    "`to_string` expects int, float, bool or string, got {t}"
                )));
            }
            return Ok(Type::Str);
        }
        _ => {
            if let Some((params, ret)) = builtin_signature(name) {
                if args.len() != params.len() {
                    return Err(CompileError::new(format!(
                        "`{name}` takes {} argument(s), got {}",
                        params.len(),
                        args.len()
                    )));
                }
                for (i, (arg, expected)) in args.iter().zip(params.iter()).enumerate() {
                    let actual = expr_type(arg, sigs, lookup)?;
                    if actual != *expected {
                        return Err(CompileError::new(format!(
                            "argument {} of `{name}`: expected {expected}, got {actual}",
                            i + 1
                        )));
                    }
                }
                return Ok(ret);
            }
        }
    }
    let sig = sigs
        .functions
        .get(name)
        .ok_or_else(|| CompileError::new(format!("undefined function `{name}`")))?;
    if args.len() != sig.params.len() {
        return Err(CompileError::new(format!(
            "function `{name}` takes {} argument(s), got {}",
            sig.params.len(),
            args.len()
        )));
    }
    for (i, (arg, expected)) in args.iter().zip(sig.params.iter()).enumerate() {
        let actual = expr_type(arg, sigs, lookup)?;
        if actual != *expected {
            return Err(CompileError::new(format!(
                "argument {} of `{name}`: expected {expected}, got {actual}",
                i + 1
            )));
        }
    }
    Ok(sig.return_type.clone())
}

fn binary_type(op: BinOp, lt: &Type, rt: &Type) -> Result<Type> {
    match op {
        BinOp::And | BinOp::Or => {
            if *lt == Type::Bool && *rt == Type::Bool {
                Ok(Type::Bool)
            } else {
                Err(CompileError::new(format!(
                    "`{}` expects bool operands, got {lt} and {rt}",
                    op.symbol()
                )))
            }
        }
        BinOp::Eq | BinOp::Ne => {
            if lt == rt && !lt.is_composite() && *lt != Type::Void {
                Ok(Type::Bool)
            } else {
                Err(CompileError::new(format!(
                    "cannot compare {lt} and {rt} with `{}`",
                    op.symbol()
                )))
            }
        }
        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
            if lt == rt && lt.is_numeric() {
                Ok(Type::Bool)
            } else {
                Err(CompileError::new(format!(
                    "`{}` expects two ints or two floats, got {lt} and {rt}",
                    op.symbol()
                )))
            }
        }
        BinOp::Add => {
            if *lt == Type::Str && *rt == Type::Str {
                Ok(Type::Str)
            } else if lt == rt && lt.is_numeric() {
                Ok(lt.clone())
            } else {
                Err(CompileError::new(format!(
                    "cannot add {lt} and {rt} (no implicit conversion; use int()/float())"
                )))
            }
        }
        BinOp::Sub | BinOp::Mul | BinOp::Div => {
            if lt == rt && lt.is_numeric() {
                Ok(lt.clone())
            } else {
                Err(CompileError::new(format!(
                    "cannot apply `{}` to {lt} and {rt} (no implicit conversion; use int()/float())",
                    op.symbol()
                )))
            }
        }
        BinOp::Mod => {
            if *lt == Type::Int && *rt == Type::Int {
                Ok(Type::Int)
            } else {
                Err(CompileError::new(format!(
                    "`%` expects two ints, got {lt} and {rt}"
                )))
            }
        }
    }
}

#[derive(Clone)]
struct VarInfo {
    ty: Type,
    mutable: bool,
}

struct Checker<'a> {
    sigs: &'a Signatures,
    scopes: Vec<HashMap<String, VarInfo>>,
    return_type: Type,
    fn_name: String,
    loop_depth: usize,
}

impl<'a> Checker<'a> {
    fn lookup(&self, name: &str) -> Option<VarInfo> {
        for scope in self.scopes.iter().rev() {
            if let Some(info) = scope.get(name) {
                return Some(info.clone());
            }
        }
        None
    }
    fn declare(&mut self, name: &str, ty: Type, mutable: bool) -> Result<()> {
        let scope = self.scopes.last_mut().expect("scope");
        if scope.contains_key(name) {
            return Err(CompileError::new(format!(
                "variable `{name}` is already declared in this scope in `{}`",
                self.fn_name
            )));
        }
        scope.insert(name.to_string(), VarInfo { ty, mutable });
        Ok(())
    }

    /// Type-check an expression, resolving array-literal element types
    /// in place. `expected` is the type the surrounding context wants,
    /// which is what makes `let a: int[] = [];` work.
    fn type_of(&mut self, expr: &mut Expr, expected: Option<&Type>) -> Result<Type> {
        match expr {
            Expr::ArrayLit { elems, elem_type } => {
                let expected_elem = match expected {
                    Some(Type::Array(elem)) => Some((**elem).clone()),
                    _ => None,
                };
                let mut inferred: Option<Type> = expected_elem.clone();
                for elem in elems.iter_mut() {
                    let elem_expected = inferred.clone();
                    let actual = self.type_of(elem, elem_expected.as_ref())?;
                    match &inferred {
                        None => inferred = Some(actual),
                        Some(want) => {
                            if actual != *want {
                                return Err(CompileError::new(format!(
                                    "array literal elements must all have the same type: \
                                     expected {want}, got {actual}"
                                )));
                            }
                        }
                    }
                }
                let elem = inferred.ok_or_else(|| {
                    CompileError::new(
                        "cannot infer the element type of an empty array `[]`; \
                         annotate it, e.g. `let a: int[] = [];`",
                    )
                })?;
                if elem == Type::Void {
                    return Err(CompileError::new("array elements cannot be void"));
                }
                *elem_type = Some(elem.clone());
                Ok(Type::Array(Box::new(elem)))
            }
            Expr::StructLit { name, fields, .. } => {
                let def = self.sigs.struct_def(name).cloned().ok_or_else(|| {
                    CompileError::new(format!("unknown struct `{name}`"))
                })?;
                let mut seen = std::collections::HashSet::new();
                for (field, value) in fields.iter_mut() {
                    if !seen.insert(field.clone()) {
                        return Err(CompileError::new(format!(
                            "duplicate field `{field}` in `{name}` literal"
                        )));
                    }
                    let field_ty = def.field_type(field).cloned().ok_or_else(|| {
                        CompileError::new(format!("struct `{name}` has no field `{field}`"))
                    })?;
                    let actual = self.type_of(value, Some(&field_ty))?;
                    if actual != field_ty {
                        return Err(CompileError::new(format!(
                            "field `{field}` of `{name}` must be {field_ty}, got {actual}"
                        )));
                    }
                }
                for (field, _) in &def.fields {
                    if !seen.contains(field) {
                        return Err(CompileError::new(format!(
                            "`{name}` literal is missing field `{field}`"
                        )));
                    }
                }
                Ok(Type::Struct(name.clone(), Vec::new()))
            }
            Expr::EnumLit { enum_name, variant, args, .. } => {
                let enum_name = enum_name.clone();
                let variant = variant.clone();
                let payload_types = {
                    let def = self.sigs.enum_def(&enum_name).ok_or_else(|| {
                        CompileError::new(format!("unknown enum `{enum_name}`"))
                    })?;
                    let variant_def = def.variant(&variant).ok_or_else(|| {
                        CompileError::new(format!(
                            "enum `{enum_name}` has no variant `{variant}`"
                        ))
                    })?;
                    if args.len() != variant_def.fields.len() {
                        return Err(CompileError::new(format!(
                            "`{enum_name}::{variant}` takes {} argument(s), got {}",
                            variant_def.fields.len(),
                            args.len()
                        )));
                    }
                    variant_def.fields.clone()
                };
                for (arg, expected) in args.iter_mut().zip(payload_types.iter()) {
                    let actual = self.type_of(arg, Some(expected))?;
                    if actual != *expected {
                        return Err(CompileError::new(format!(
                            "`{enum_name}::{variant}` argument: expected {expected}, got {actual}"
                        )));
                    }
                }
                Ok(Type::Enum(enum_name, Vec::new()))
            }
            Expr::Match { scrutinee, arms } => {
                let scrutinee_ty = self.type_of(scrutinee, None)?;
                let patterns: Vec<&Pattern> =
                    arms.iter().map(|arm| &arm.pattern).collect();
                check_exhaustive(&patterns, &scrutinee_ty, self.sigs)?;
                let expected = expected.cloned();
                let mut result_ty: Option<Type> = None;
                for arm in arms.iter_mut() {
                    let bindings =
                        validate_pattern(&arm.pattern, &scrutinee_ty, self.sigs)?;
                    self.scopes.push(HashMap::new());
                    let mut declare_result = Ok(());
                    for (binding, ty) in &bindings {
                        if let Err(e) = self.declare(binding, ty.clone(), false) {
                            declare_result = Err(e);
                            break;
                        }
                    }
                    let arm_expected = expected.clone().or_else(|| result_ty.clone());
                    let arm_result = declare_result
                        .and_then(|_| self.type_of(&mut arm.expr, arm_expected.as_ref()));
                    self.scopes.pop();
                    let arm_ty = arm_result?;
                    match &result_ty {
                        None => result_ty = Some(arm_ty),
                        Some(want) => {
                            if arm_ty != *want {
                                return Err(CompileError::new(format!(
                                    "match arms must all have the same type: expected {want}, got {arm_ty}"
                                )));
                            }
                        }
                    }
                }
                Ok(result_ty.expect("match has arms"))
            }
            Expr::Lambda { .. } | Expr::CallExpr { .. } => {
                return Err(crate::error::CompileError::new(
                    "internal error: closure was not lowered before this stage",
                ))
            }
            Expr::Call { name, args, .. } => {
                // Pass expected types into arguments so empty arrays
                // work there too: `take([])` where take wants int[].
                let param_types: Option<Vec<Type>> = if name == "push" && args.len() == 2 {
                    // push's value type comes from the array argument;
                    // handled by checking the array first below.
                    None
                } else {
                    self.sigs.functions.get(name).map(|sig| sig.params.clone())
                };
                if name == "push" && args.len() == 2 {
                    let array_ty = self.type_of(&mut args[0], None)?;
                    let elem = match &array_ty {
                        Type::Array(elem) => (**elem).clone(),
                        other => {
                            return Err(CompileError::new(format!(
                                "`push` expects an array as its first argument, got {other}"
                            )))
                        }
                    };
                    let value_ty = self.type_of(&mut args[1], Some(&elem))?;
                    if value_ty != elem {
                        return Err(CompileError::new(format!(
                            "`push` value must be {elem}, got {value_ty}"
                        )));
                    }
                    return Ok(Type::Void);
                }
                for (i, arg) in args.iter_mut().enumerate() {
                    let arg_expected = param_types
                        .as_ref()
                        .and_then(|params| params.get(i))
                        .cloned();
                    self.type_of(arg, arg_expected.as_ref())?;
                }
                // Now that nested literals are resolved, the shared
                // immutable rules can validate the call itself.
                let sigs = self.sigs;
                let scopes = &self.scopes;
                call_type(name, args, sigs, &|var| {
                    for scope in scopes.iter().rev() {
                        if let Some(info) = scope.get(var) {
                            return Some(info.ty.clone());
                        }
                    }
                    None
                })
            }
            Expr::Index { target, index } => {
                self.type_of(target, None)?;
                self.type_of(index, None)?;
                let sigs = self.sigs;
                let scopes = &self.scopes;
                expr_type(expr, sigs, &|var| {
                    for scope in scopes.iter().rev() {
                        if let Some(info) = scope.get(var) {
                            return Some(info.ty.clone());
                        }
                    }
                    None
                })
            }
            Expr::Field { target, .. } => {
                self.type_of(target, None)?;
                let sigs = self.sigs;
                let scopes = &self.scopes;
                expr_type(expr, sigs, &|var| {
                    for scope in scopes.iter().rev() {
                        if let Some(info) = scope.get(var) {
                            return Some(info.ty.clone());
                        }
                    }
                    None
                })
            }
            Expr::Unary { expr: inner, .. } => {
                self.type_of(inner, None)?;
                let sigs = self.sigs;
                let scopes = &self.scopes;
                expr_type(expr, sigs, &|var| {
                    for scope in scopes.iter().rev() {
                        if let Some(info) = scope.get(var) {
                            return Some(info.ty.clone());
                        }
                    }
                    None
                })
            }
            Expr::Binary { left, right, .. } => {
                self.type_of(left, None)?;
                self.type_of(right, None)?;
                let sigs = self.sigs;
                let scopes = &self.scopes;
                expr_type(expr, sigs, &|var| {
                    for scope in scopes.iter().rev() {
                        if let Some(info) = scope.get(var) {
                            return Some(info.ty.clone());
                        }
                    }
                    None
                })
            }
            _ => {
                let sigs = self.sigs;
                let scopes = &self.scopes;
                expr_type(expr, sigs, &|var| {
                    for scope in scopes.iter().rev() {
                        if let Some(info) = scope.get(var) {
                            return Some(info.ty.clone());
                        }
                    }
                    None
                })
            }
        }
    }

    fn block(&mut self, stmts: &mut [Stmt]) -> Result<()> {
        self.scopes.push(HashMap::new());
        let mut result = Ok(());
        for stmt in stmts.iter_mut() {
            if let Err(e) = self.stmt(stmt) {
                result = Err(e);
                break;
            }
        }
        self.scopes.pop();
        result
    }

    fn stmt(&mut self, stmt: &mut Stmt) -> Result<()> {
        match stmt {
            Stmt::Let { name, mutable, ty, init } => {
                let name = name.clone();
                let mutable = *mutable;
                let declared = ty.clone();
                if let Some(declared) = &declared {
                    validate_type(declared, self.sigs, &format!("variable `{name}`"))?;
                    if *declared == Type::Void {
                        return Err(CompileError::new(format!(
                            "variable `{name}` cannot have type void"
                        )));
                    }
                }
                let init_ty = self.type_of(init, declared.as_ref())?;
                if init_ty == Type::Void {
                    return Err(CompileError::new(format!(
                        "cannot assign void to variable `{name}`"
                    )));
                }
                if let Some(declared) = &declared {
                    if *declared != init_ty {
                        return Err(CompileError::new(format!(
                            "variable `{name}` declared as {declared} but initialized with {init_ty}"
                        )));
                    }
                }
                self.declare(&name, init_ty, mutable)
            }
            Stmt::Assign { name, expr } => {
                let name = name.clone();
                let info = self.lookup(&name).ok_or_else(|| {
                    CompileError::new(format!("assignment to undefined variable `{name}`"))
                })?;
                if !info.mutable {
                    return Err(CompileError::new(format!(
                        "cannot assign to immutable variable `{name}` (declare it with `let mut`)"
                    )));
                }
                let expr_ty = self.type_of(expr, Some(&info.ty))?;
                if expr_ty != info.ty {
                    return Err(CompileError::new(format!(
                        "cannot assign {expr_ty} to variable `{name}` of type {}",
                        info.ty
                    )));
                }
                Ok(())
            }
            Stmt::IndexAssign { target, index, expr } => {
                let target_ty = self.type_of(target, None)?;
                let elem = match &target_ty {
                    Type::Array(elem) => (**elem).clone(),
                    other => {
                        return Err(CompileError::new(format!(
                            "cannot index-assign {other}"
                        )))
                    }
                };
                let index_ty = self.type_of(index, None)?;
                if index_ty != Type::Int {
                    return Err(CompileError::new(format!(
                        "array index must be int, got {index_ty}"
                    )));
                }
                let value_ty = self.type_of(expr, Some(&elem))?;
                if value_ty != elem {
                    return Err(CompileError::new(format!(
                        "cannot assign {value_ty} to an element of type {elem}"
                    )));
                }
                Ok(())
            }
            Stmt::FieldAssign { target, field, expr } => {
                let field = field.clone();
                let target_ty = self.type_of(target, None)?;
                let field_ty = match &target_ty {
                    Type::Struct(name, _) => {
                        let def = self.sigs.struct_def(name).ok_or_else(|| {
                            CompileError::new(format!("unknown struct `{name}`"))
                        })?;
                        def.field_type(&field).cloned().ok_or_else(|| {
                            CompileError::new(format!(
                                "struct `{name}` has no field `{field}`"
                            ))
                        })?
                    }
                    other => {
                        return Err(CompileError::new(format!(
                            "cannot assign field `{field}` on {other}"
                        )))
                    }
                };
                let value_ty = self.type_of(expr, Some(&field_ty))?;
                if value_ty != field_ty {
                    return Err(CompileError::new(format!(
                        "cannot assign {value_ty} to field `{field}` of type {field_ty}"
                    )));
                }
                Ok(())
            }
            Stmt::Print(expr) => {
                let t = self.type_of(expr, None)?;
                if t == Type::Void || t.is_composite() {
                    return Err(CompileError::new(format!(
                        "cannot print {t} (print a field or element instead)"
                    )));
                }
                Ok(())
            }
            Stmt::Return(expr) => {
                let expected = self.return_type.clone();
                match (expected.clone(), expr) {
                    (Type::Void, None) => Ok(()),
                    (Type::Void, Some(_)) => Err(CompileError::new(format!(
                        "function `{}` returns void but `return` has a value",
                        self.fn_name
                    ))),
                    (expected, None) => Err(CompileError::new(format!(
                        "function `{}` must return {expected}, but `return` has no value",
                        self.fn_name
                    ))),
                    (expected, Some(expr)) => {
                        let actual = self.type_of(expr, Some(&expected))?;
                        if actual != expected {
                            return Err(CompileError::new(format!(
                                "function `{}` must return {expected}, got {actual}",
                                self.fn_name
                            )));
                        }
                        Ok(())
                    }
                }
            }
            Stmt::If { cond, then_block, else_block } => {
                let cond_ty = self.type_of(cond, None)?;
                if cond_ty != Type::Bool {
                    return Err(CompileError::new(format!(
                        "if condition must be bool, got {cond_ty}"
                    )));
                }
                self.block(then_block)?;
                if let Some(else_block) = else_block {
                    self.block(else_block)?;
                }
                Ok(())
            }
            Stmt::While { cond, body } => {
                let cond_ty = self.type_of(cond, None)?;
                if cond_ty != Type::Bool {
                    return Err(CompileError::new(format!(
                        "while condition must be bool, got {cond_ty}"
                    )));
                }
                self.loop_depth += 1;
                let result = self.block(body);
                self.loop_depth -= 1;
                result
            }
            Stmt::For { var, start, end, body } => {
                let var = var.clone();
                let start_ty = self.type_of(start, None)?;
                let end_ty = self.type_of(end, None)?;
                if start_ty != Type::Int || end_ty != Type::Int {
                    return Err(CompileError::new(format!(
                        "for range bounds must be int, got {start_ty}..{end_ty}"
                    )));
                }
                self.scopes.push(HashMap::new());
                let declare_result = self.declare(&var, Type::Int, false);
                let result = declare_result.and_then(|_| {
                    self.loop_depth += 1;
                    let r = self.block(body);
                    self.loop_depth -= 1;
                    r
                });
                self.scopes.pop();
                result
            }
            Stmt::ForEach { var, iterable, body } => {
                let var = var.clone();
                let iterable_ty = self.type_of(iterable, None)?;
                let elem = match &iterable_ty {
                    Type::Array(elem) => (**elem).clone(),
                    other => {
                        return Err(CompileError::new(format!(
                            "for-each expects an array, got {other}"
                        )))
                    }
                };
                self.scopes.push(HashMap::new());
                let declare_result = self.declare(&var, elem, false);
                let result = declare_result.and_then(|_| {
                    self.loop_depth += 1;
                    let r = self.block(body);
                    self.loop_depth -= 1;
                    r
                });
                self.scopes.pop();
                result
            }
            Stmt::Break => {
                if self.loop_depth == 0 {
                    Err(CompileError::new("`break` outside of a loop"))
                } else {
                    Ok(())
                }
            }
            Stmt::Continue => {
                if self.loop_depth == 0 {
                    Err(CompileError::new("`continue` outside of a loop"))
                } else {
                    Ok(())
                }
            }
            Stmt::Match { scrutinee, arms } => {
                let scrutinee_ty = self.type_of(scrutinee, None)?;
                let patterns: Vec<&Pattern> =
                    arms.iter().map(|arm| &arm.pattern).collect();
                check_exhaustive(&patterns, &scrutinee_ty, self.sigs)?;
                for arm in arms.iter_mut() {
                    let bindings =
                        validate_pattern(&arm.pattern, &scrutinee_ty, self.sigs)?;
                    self.scopes.push(HashMap::new());
                    let mut result = Ok(());
                    for (binding, ty) in &bindings {
                        if let Err(e) = self.declare(binding, ty.clone(), false) {
                            result = Err(e);
                            break;
                        }
                    }
                    if result.is_ok() {
                        result = self.block(&mut arm.body);
                    }
                    self.scopes.pop();
                    result?;
                }
                Ok(())
            }
            Stmt::Expr(expr) => {
                self.type_of(expr, None)?;
                Ok(())
            }
            Stmt::Block(stmts) => self.block(stmts),
        }
    }
}

fn definitely_returns(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|stmt| match stmt {
        Stmt::Return(_) => true,
        Stmt::Block(inner) => definitely_returns(inner),
        Stmt::If { then_block, else_block: Some(else_block), .. } => {
            definitely_returns(then_block) && definitely_returns(else_block)
        }
        Stmt::Match { arms, .. } => {
            !arms.is_empty() && arms.iter().all(|arm| definitely_returns(&arm.body))
        }
        _ => false,
    })
}

/// The parser cannot tell struct type names from enum type names, so
/// it records both as `Type::Struct`. Rewrite enum names to
/// `Type::Enum` once declarations are known.
fn resolve_type_names(program: &mut Program) {
    let enum_names: std::collections::HashSet<String> =
        program.enums.iter().map(|e| e.name.clone()).collect();
    if enum_names.is_empty() {
        return;
    }
    fn resolve(ty: &mut Type, enum_names: &std::collections::HashSet<String>) {
        match ty {
            Type::Struct(name, args) if enum_names.contains(name) => {
                *ty = Type::Enum(name.clone(), args.clone());
            }
            Type::Array(elem) => resolve(elem, enum_names),
            Type::Struct(_, args) | Type::Enum(_, args) => {
                for arg in args.iter_mut() {
                    resolve(arg, enum_names);
                }
            }
            Type::Func(params, ret) => {
                for param in params.iter_mut() {
                    resolve(param, enum_names);
                }
                resolve(ret, enum_names);
            }
            _ => {}
        }
    }
    fn resolve_stmts(stmts: &mut [Stmt], enum_names: &std::collections::HashSet<String>) {
        for stmt in stmts.iter_mut() {
            match stmt {
                Stmt::Let { ty: Some(ty), .. } => resolve(ty, enum_names),
                Stmt::If { then_block, else_block, .. } => {
                    resolve_stmts(then_block, enum_names);
                    if let Some(else_block) = else_block {
                        resolve_stmts(else_block, enum_names);
                    }
                }
                Stmt::While { body, .. } | Stmt::For { body, .. }
                | Stmt::ForEach { body, .. } | Stmt::Block(body) => {
                    resolve_stmts(body, enum_names)
                }
                Stmt::Match { arms, .. } => {
                    for arm in arms.iter_mut() {
                        resolve_stmts(&mut arm.body, enum_names);
                    }
                }
                _ => {}
            }
        }
    }
    for st in program.structs.iter_mut() {
        for (_, ty) in st.fields.iter_mut() {
            resolve(ty, &enum_names);
        }
    }
    for en in program.enums.iter_mut() {
        for variant in en.variants.iter_mut() {
            for ty in variant.fields.iter_mut() {
                resolve(ty, &enum_names);
            }
        }
    }
    for f in program.functions.iter_mut() {
        for (_, ty) in f.params.iter_mut() {
            resolve(ty, &enum_names);
        }
        resolve(&mut f.return_type, &enum_names);
        resolve_stmts(&mut f.body, &enum_names);
    }
}

/// Type-check a program, resolving array-literal element types in place.
pub fn check(program: &mut Program) -> Result<Signatures> {
    resolve_type_names(program);
    let sigs = signatures(program)?;
    for f in program.functions.iter_mut() {
        let mut checker = Checker {
            sigs: &sigs,
            scopes: vec![HashMap::new()],
            return_type: f.return_type.clone(),
            fn_name: f.name.clone(),
            loop_depth: 0,
        };
        for (pname, pty) in &f.params {
            checker.declare(pname, pty.clone(), false)?;
        }
        for stmt in f.body.iter_mut() {
            checker.stmt(stmt)?;
        }
        if f.return_type != Type::Void && !definitely_returns(&f.body) {
            return Err(CompileError::new(format!(
                "function `{}` may finish without returning {}",
                f.name, f.return_type
            )));
        }
    }
    Ok(sigs)
}

#[cfg(test)]
mod tests {
    use crate::parser::parse;
    use super::*;

    #[test]
    fn rejects_type_mismatch() {
        let mut prog = parse("fn main() -> int { let x: int = true; return x; }").unwrap();
        assert!(check(&mut prog).is_err());
    }

    #[test]
    fn rejects_immutable_assignment() {
        let mut prog = parse("fn main() -> int { let x = 1; x = 2; return x; }").unwrap();
        assert!(check(&mut prog).is_err());
    }

    #[test]
    fn rejects_missing_return() {
        let mut prog =
            parse("fn f() -> int { let x = 1; } fn main() -> int { return f(); }").unwrap();
        assert!(check(&mut prog).is_err());
    }

    #[test]
    fn checks_arrays_and_structs() {
        let mut prog = parse(
            "struct Point { x: int, y: int }
             fn main() -> int {
                 let points: Point[] = [];
                 push(points, Point { x: 1, y: 2 });
                 let p = points[0];
                 p.x = 10;
                 return p.x + len(points);
             }",
        )
        .unwrap();
        assert!(check(&mut prog).is_ok());
    }

    #[test]
    fn checks_enums_and_match() {
        let mut prog = parse(
            "enum Shape { Circle(float), Rect(float, float), Unit }
             fn area(shape: Shape) -> float {
                 return match shape {
                     Shape::Circle(r) => 3.14 * r * r,
                     Shape::Rect(w, h) => w * h,
                     Shape::Unit => 0.0
                 };
             }
             fn main() -> int { print(area(Shape::Unit)); return 0; }",
        )
        .unwrap();
        assert!(check(&mut prog).is_ok());
    }

    #[test]
    fn rejects_non_exhaustive_match() {
        let mut prog = parse(
            "enum Shape { Circle(float), Unit }
             fn main() -> int {
                 let s = Shape::Unit;
                 match s { Shape::Unit => { print(1); } }
                 return 0;
             }",
        )
        .unwrap();
        assert!(check(&mut prog).is_err());
    }

    #[test]
    fn rejects_bad_struct_literal() {
        let mut prog = parse(
            "struct Point { x: int, y: int }
             fn main() -> int { let p = Point { x: 1 }; return p.x; }",
        )
        .unwrap();
        assert!(check(&mut prog).is_err());
    }
}
