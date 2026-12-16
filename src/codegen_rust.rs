use crate::ast::*;
use crate::checker::Signatures;
use crate::codegen::{fn_name, VarScope};
use crate::error::Result;

fn rust_type(ty: &Type) -> String {
    match ty {
        Type::Int => "i64".to_string(),
        Type::Float => "f64".to_string(),
        Type::Bool => "bool".to_string(),
        Type::Str => "String".to_string(),
        Type::Void => "()".to_string(),
        // Reference semantics, matching every other target.
        Type::Array(elem) => {
            format!("std::rc::Rc<std::cell::RefCell<Vec<{}>>>", rust_type(elem))
        }
        Type::Struct(name, _) => format!("std::rc::Rc<std::cell::RefCell<Uni_{name}>>"),
        Type::Enum(name, _) => format!("std::rc::Rc<std::cell::RefCell<Uni_{name}>>"),
        Type::Generic(_) | Type::Func(..) => unreachable!("lowered before codegen"),
    }
}


/// Runtime helpers for the stdlib primitive builtins, emitted into
/// every generated program (dead_code is allowed, so unused helpers
/// cost nothing). Semantics match the VM exactly.
const RUNTIME_HELPERS: &str = r#"
fn uni__flush_stdout() {
    use std::io::Write;
    let _ = std::io::stdout().flush();
}

/// Report a runtime error as one clean line on stderr and exit 1,
/// preserving anything already printed to stdout.
fn uni__runtime_error(message: String) -> ! {
    uni__flush_stdout();
    let message = message.replace(['\r', '\n'], " ");
    if message.starts_with("runtime error:") {
        eprintln!("{message}");
    } else {
        eprintln!("runtime error: {message}");
    }
    std::process::exit(1);
}

fn uni__panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        s.to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown runtime error".to_string()
    }
}

fn uni__idiv(a: i64, b: i64) -> i64 {
    if b == 0 {
        uni__runtime_error("runtime error: division by zero".to_string());
    }
    a.wrapping_div(b)
}

fn uni__imod(a: i64, b: i64) -> i64 {
    if b == 0 {
        uni__runtime_error("runtime error: modulo by zero".to_string());
    }
    a.wrapping_rem(b)
}

fn uni__index<T: Clone>(a: &std::rc::Rc<std::cell::RefCell<Vec<T>>>, i: i64) -> T {
    let items = a.borrow();
    if i < 0 || i >= items.len() as i64 {
        let len = items.len();
        drop(items);
        uni__runtime_error(format!(
            "runtime error: array index {i} out of bounds (length {len})"
        ));
    }
    items[i as usize].clone()
}

fn uni__index_set<T>(a: &std::rc::Rc<std::cell::RefCell<Vec<T>>>, i: i64, v: T) {
    let mut items = a.borrow_mut();
    if i < 0 || i >= items.len() as i64 {
        let len = items.len();
        drop(items);
        uni__runtime_error(format!(
            "runtime error: array index {i} out of bounds (length {len})"
        ));
    }
    items[i as usize] = v;
}

fn uni__pop<T>(a: &std::rc::Rc<std::cell::RefCell<Vec<T>>>) -> T {
    match a.borrow_mut().pop() {
        Some(v) => v,
        None => uni__runtime_error("runtime error: pop from empty array".to_string()),
    }
}

fn uni_stdlib_args() -> std::rc::Rc<std::cell::RefCell<Vec<String>>> {
    // Lossy conversion: invalid UTF-8 in an argument becomes U+FFFD
    // instead of panicking (std::env::args panics on invalid UTF-8).
    std::rc::Rc::new(std::cell::RefCell::new(
        std::env::args_os()
            .skip(1)
            .map(|a| a.to_string_lossy().into_owned())
            .collect(),
    ))
}

std::thread_local! {
    static UNI_STDIN: std::cell::RefCell<std::io::BufReader<std::io::Stdin>> =
        std::cell::RefCell::new(std::io::BufReader::new(std::io::stdin()));
}

fn uni_stdlib_read_line() -> String {
    use std::io::BufRead;
    // Read raw bytes and decode lossily: invalid UTF-8 becomes
    // U+FFFD instead of an error / empty line.
    let mut bytes = Vec::new();
    UNI_STDIN.with(|stdin| {
        let _ = stdin.borrow_mut().read_until(b'\n', &mut bytes);
    });
    let mut line = String::from_utf8_lossy(&bytes).into_owned();
    while line.ends_with('\n') || line.ends_with('\r') {
        line.pop();
    }
    line
}

fn uni_stdlib_read_file(path: String) -> String {
    match std::fs::read(&path) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(e) => uni__runtime_error(format!(
            "runtime error: cannot read file `{path}`: {e}"
        )),
    }
}

fn uni_stdlib_write_file(path: String, contents: String) {
    if let Err(e) = std::fs::write(&path, contents) {
        uni__runtime_error(format!(
            "runtime error: cannot write file `{path}`: {e}"
        ));
    }
}

fn uni_stdlib_exit(code: i64) {
    uni__flush_stdout();
    std::process::exit(code as i32);
}

fn uni_stdlib_parse_int(s: String) -> i64 {
    s.trim().parse::<i64>().unwrap_or(0)
}

fn uni_stdlib_parse_float(s: String) -> f64 {
    s.trim().parse::<f64>().unwrap_or(f64::NAN)
}

fn uni_stdlib_to_string_float(v: f64) -> String {
    if v.is_nan() {
        "NaN".to_string()
    } else if v.is_infinite() {
        if v > 0.0 { "Infinity".to_string() } else { "-Infinity".to_string() }
    } else {
        format!("{:?}", v)
    }
}

fn uni_stdlib_substr(s: String, start: i64, len: i64) -> String {
    let bytes = s.as_bytes();
    let start = start.clamp(0, bytes.len() as i64) as usize;
    let len = len.max(0) as usize;
    let end = start.saturating_add(len).min(bytes.len());
    String::from_utf8_lossy(&bytes[start..end]).into_owned()
}

fn uni_stdlib_char_at(s: String, i: i64) -> String {
    if i < 0 || i as usize >= s.len() {
        String::new()
    } else {
        (s.as_bytes()[i as usize] as char).to_string()
    }
}

fn uni_stdlib_char_code(s: String, i: i64) -> i64 {
    if i < 0 || i as usize >= s.len() {
        -1
    } else {
        s.as_bytes()[i as usize] as i64
    }
}

fn uni_stdlib_from_char_code(n: i64) -> String {
    match if n < 0 || n > 0x10FFFF { None } else { char::from_u32(n as u32) } {
        Some(c) => c.to_string(),
        None => String::new(),
    }
}

"#;

pub fn generate(program: &Program, sigs: &Signatures) -> Result<String> {
    let mut gen = Gen { sigs, scope: VarScope::new(), out: String::new(), indent: 0 };
    gen.out
        .push_str("// Generated by UniC (universal compiler). Do not edit.\n#![allow(unused_mut, unused_variables, dead_code, unused_parens, while_true, non_camel_case_types, non_snake_case)]\n\n");
    gen.out.push_str(RUNTIME_HELPERS);
    for st in &program.structs {
        gen.out.push_str(&format!("struct Uni_{} {{\n", st.name));
        for (field, ty) in &st.fields {
            gen.out.push_str(&format!("    {field}: {},\n", rust_type(ty)));
        }
        gen.out.push_str("}\n\n");
    }
    for en in &program.enums {
        gen.out.push_str(&format!("enum Uni_{} {{\n", en.name));
        for variant in &en.variants {
            if variant.fields.is_empty() {
                gen.out.push_str(&format!("    {},\n", variant.name));
            } else {
                let fields: Vec<String> =
                    variant.fields.iter().map(rust_type).collect();
                gen.out.push_str(&format!(
                    "    {}({}),\n",
                    variant.name,
                    fields.join(", ")
                ));
            }
        }
        gen.out.push_str("}\n\n");
    }
    for f in &program.functions {
        gen.function(f)?;
    }
    let main = program.function("main").expect("checked main");
    // Runtime errors exit 1 with one clean line on stderr, never a
    // panic (rc 101) with a backtrace note. Known error sites call
    // uni__runtime_error directly; catch_unwind with a silenced panic
    // hook is the backstop for any other panic. exit(code) calls
    // process::exit itself, so it is not swallowed here.
    if main.return_type == Type::Int {
        gen.out.push_str(
            "fn main() {\n\
             \x20   std::panic::set_hook(Box::new(|_| {}));\n\
             \x20   match std::panic::catch_unwind(uni_main) {\n\
             \x20       Ok(code) => { uni__flush_stdout(); std::process::exit(code as i32); }\n\
             \x20       Err(payload) => uni__runtime_error(uni__panic_message(payload)),\n\
             \x20   }\n\
             }\n",
        );
    } else {
        gen.out.push_str(
            "fn main() {\n\
             \x20   std::panic::set_hook(Box::new(|_| {}));\n\
             \x20   match std::panic::catch_unwind(uni_main) {\n\
             \x20       Ok(()) => uni__flush_stdout(),\n\
             \x20       Err(payload) => uni__runtime_error(uni__panic_message(payload)),\n\
             \x20   }\n\
             }\n",
        );
    }
    Ok(gen.out)
}

struct Gen<'a> {
    sigs: &'a Signatures,
    scope: VarScope,
    out: String,
    indent: usize,
}

impl<'a> Gen<'a> {
    fn line(&mut self, text: &str) {
        for _ in 0..self.indent {
            self.out.push_str("    ");
        }
        self.out.push_str(text);
        self.out.push('\n');
    }

    fn function(&mut self, f: &Function) -> Result<()> {
        self.scope = VarScope::new();
        let mut params = Vec::new();
        for (pname, pty) in &f.params {
            let unique = self.scope.declare(pname, pty.clone());
            params.push(format!("mut {unique}: {}", rust_type(pty)));
        }
        self.line(&format!(
            "fn {}({}) -> {} {{",
            fn_name(&f.name),
            params.join(", "),
            rust_type(&f.return_type)
        ));
        self.indent += 1;
        for stmt in &f.body {
            self.stmt(stmt)?;
        }
        self.indent -= 1;
        self.line("}");
        self.out.push('\n');
        Ok(())
    }

    fn block(&mut self, stmts: &[Stmt]) -> Result<()> {
        self.scope.push();
        self.line("{");
        self.indent += 1;
        for stmt in stmts {
            self.stmt(stmt)?;
        }
        self.indent -= 1;
        self.line("}");
        self.scope.pop();
        Ok(())
    }

    /// Render a Rust match pattern, declaring bindings in scope.
    /// Returns (pattern text, binding unique names to clone in the arm).
    fn rust_pattern(&mut self, pattern: &Pattern) -> (String, Vec<String>) {
        match pattern {
            Pattern::Wildcard => ("_".to_string(), Vec::new()),
            Pattern::Variant { enum_name, variant, bindings } => {
                let def = self.sigs.enum_def(enum_name).expect("checked enum");
                let variant_def = def.variant(variant).expect("checked variant");
                let mut parts = Vec::new();
                let mut clones = Vec::new();
                for (index, binding) in bindings.iter().enumerate() {
                    if binding == "_" {
                        parts.push("_".to_string());
                    } else {
                        let ty = variant_def.fields[index].clone();
                        let unique = self.scope.declare(binding, ty);
                        parts.push(unique.clone());
                        clones.push(unique);
                    }
                }
                if parts.is_empty() {
                    (format!("Uni_{enum_name}::{variant}"), clones)
                } else {
                    (format!("Uni_{enum_name}::{variant}({})", parts.join(", ")), clones)
                }
            }
        }
    }

    fn stmt(&mut self, stmt: &Stmt) -> Result<()> {
        match stmt {
            Stmt::Let { name, init, .. } => {
                let ty = self.scope.type_of(init, self.sigs)?;
                let value = self.expr(init)?;
                let unique = self.scope.declare(name, ty.clone());
                self.line(&format!("let mut {unique}: {} = {value};", rust_type(&ty)));
            }
            Stmt::Assign { name, expr } => {
                let value = self.expr(expr)?;
                let unique = self.scope.lookup_name(name)?;
                self.line(&format!("{unique} = {value};"));
            }
            Stmt::IndexAssign { target, index, expr } => {
                let target = self.expr(target)?;
                let index = self.expr(index)?;
                let value = self.expr(expr)?;
                self.line("{");
                self.indent += 1;
                self.line(&format!("let uni__target = {target};"));
                self.line(&format!("let uni__assign_index = {index};"));
                self.line(&format!("let uni__value = {value};"));
                self.line("uni__index_set(&uni__target, uni__assign_index, uni__value);");
                self.indent -= 1;
                self.line("}");
            }
            Stmt::FieldAssign { target, field, expr } => {
                let target = self.expr(target)?;
                let value = self.expr(expr)?;
                self.line("{");
                self.indent += 1;
                self.line(&format!("let uni__target = {target};"));
                self.line(&format!("let uni__value = {value};"));
                self.line(&format!("uni__target.borrow_mut().{field} = uni__value;"));
                self.indent -= 1;
                self.line("}");
            }
            Stmt::Print(expr) => {
                // Floats print in canonical Uni format (Rust
                // `{:?}` via the stdlib helper), not Display:
                // 1.0 and 1e16, not 1 and 10000000000000000.
                let ty = self.scope.type_of(expr, self.sigs)?;
                let value = self.expr(expr)?;
                if ty == Type::Float {
                    self.line(&format!(
                        "println!(\"{{}}\", uni_stdlib_to_string_float({value}));"
                    ));
                } else {
                    self.line(&format!("println!(\"{{}}\", {value});"));
                }
            }
            Stmt::Return(Some(expr)) => {
                let value = self.expr(expr)?;
                self.line(&format!("return {value};"));
            }
            Stmt::Return(None) => self.line("return;"),
            Stmt::If { cond, then_block, else_block } => {
                let cond = self.expr(cond)?;
                self.line(&format!("if {cond}"));
                self.block(then_block)?;
                if let Some(else_block) = else_block {
                    self.line("else");
                    self.block(else_block)?;
                }
            }
            Stmt::While { cond, body } => {
                let cond = self.expr(cond)?;
                self.line(&format!("while {cond}"));
                self.block(body)?;
            }
            Stmt::For { var, start, end, body } => {
                let start_value = self.expr(start)?;
                let end_value = self.expr(end)?;
                self.scope.push();
                let unique = self.scope.declare(var, Type::Int);
                let end_unique = self.scope.declare("__end", Type::Int);
                self.line(&format!("let {end_unique}: i64 = {end_value};"));
                self.line(&format!("for {unique} in ({start_value})..{end_unique}"));
                self.scope.push();
                self.line("{");
                self.indent += 1;
                // loop variable is immutable in Uni; bind a mutable
                // shadow so generated code is uniform
                self.line(&format!("let mut {unique} = {unique};"));
                for stmt in body {
                    self.stmt(stmt)?;
                }
                self.indent -= 1;
                self.line("}");
                self.scope.pop();
                self.scope.pop();
            }
            Stmt::ForEach { var, iterable, body } => {
                let elem = match self.scope.type_of(iterable, self.sigs)? {
                    Type::Array(elem) => *elem,
                    _ => unreachable!("checked for-each"),
                };
                let iterable_value = self.expr(iterable)?;
                self.scope.push();
                let unique = self.scope.declare(var, elem);
                self.line("{");
                self.indent += 1;
                self.line(&format!(
                    "let uni__snapshot = ({iterable_value}).borrow().clone();"
                ));
                self.line(&format!("for {unique} in uni__snapshot"));
                self.scope.push();
                self.line("{");
                self.indent += 1;
                self.line(&format!("let mut {unique} = {unique};"));
                for stmt in body {
                    self.stmt(stmt)?;
                }
                self.indent -= 1;
                self.line("}");
                self.scope.pop();
                self.indent -= 1;
                self.line("}");
                self.scope.pop();
            }
            Stmt::Match { scrutinee, arms } => {
                let scrut_ty = self.scope.type_of(scrutinee, self.sigs)?;
                let scrut_value = self.expr(scrutinee)?;
                self.scope.push();
                let scrut_unique = self.scope.declare("__scrut", scrut_ty);
                self.line("{");
                self.indent += 1;
                self.line(&format!("let {scrut_unique} = {scrut_value};"));
                self.line(&format!("match &*{scrut_unique}.borrow()"));
                self.line("{");
                self.indent += 1;
                for arm in arms {
                    self.scope.push();
                    let (pattern, clones) = self.rust_pattern(&arm.pattern);
                    self.line(&format!("{pattern} =>"));
                    self.line("{");
                    self.indent += 1;
                    for unique in &clones {
                        self.line(&format!("let {unique} = {unique}.clone();"));
                    }
                    for stmt in &arm.body {
                        self.stmt(stmt)?;
                    }
                    self.indent -= 1;
                    self.line("}");
                    self.scope.pop();
                }
                self.indent -= 1;
                self.line("};");
                self.indent -= 1;
                self.line("}");
                self.scope.pop();
            }
            Stmt::Break => self.line("break;"),
            Stmt::Continue => self.line("continue;"),
            Stmt::Expr(expr) => {
                let ty = self.scope.type_of(expr, self.sigs)?;
                let value = self.expr(expr)?;
                if ty == Type::Void {
                    self.line(&format!("{value};"));
                } else {
                    self.line(&format!("let _ = {value};"));
                }
            }
            Stmt::Block(stmts) => self.block(stmts)?,
        }
        Ok(())
    }

    fn expr(&mut self, expr: &Expr) -> Result<String> {
        Ok(match expr {
            Expr::Int(v) => {
                if *v == i64::MIN {
                    "i64::MIN".to_string()
                } else {
                    format!("{v}i64")
                }
            }
            Expr::Float(v) => {
                if v.is_nan() {
                    "f64::NAN".to_string()
                } else if v.is_infinite() {
                    if *v > 0.0 {
                        "f64::INFINITY".to_string()
                    } else {
                        "f64::NEG_INFINITY".to_string()
                    }
                } else {
                    format!("{}f64", format_float(*v))
                }
            }
            Expr::Bool(v) => v.to_string(),
            Expr::Str(s) => format!("\"{}\".to_string()", escape_string(s)),
            Expr::Var(name) => {
                let (unique, ty) = self
                    .scope
                    .lookup(name)
                    .ok_or_else(|| crate::error::CompileError::new(format!("undefined variable `{name}`")))?;
                if ty == Type::Str || ty.is_composite() {
                    format!("{unique}.clone()")
                } else {
                    unique
                }
            }
            Expr::Unary { op, expr } => {
                let ty = self.scope.type_of(expr, self.sigs)?;
                let inner = self.expr(expr)?;
                match op {
                    // Wrapping, so -INT64_MIN does not panic in
                    // debug builds and matches every other target.
                    UnOp::Neg if ty == Type::Int => format!("(({inner}).wrapping_neg())"),
                    UnOp::Neg => format!("(-({inner}))"),
                    UnOp::Not => format!("(!({inner}))"),
                }
            }
            Expr::Binary { op, left, right } => {
                let left_ty = self.scope.type_of(left, self.sigs)?;
                let l = self.expr(left)?;
                let r = self.expr(right)?;
                if *op == BinOp::Add && left_ty == Type::Str {
                    format!("format!(\"{{}}{{}}\", {l}, {r})")
                } else if left_ty == Type::Int && *op == BinOp::Div {
                    // Clean runtime error on division by zero;
                    // wrapping_div inside also handles INT64_MIN / -1.
                    format!("uni__idiv({l}, {r})")
                } else if left_ty == Type::Int && *op == BinOp::Mod {
                    format!("uni__imod({l}, {r})")
                } else if left_ty == Type::Int
                    && matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul)
                {
                    // Uni int arithmetic wraps on every target.
                    let method = match op {
                        BinOp::Add => "wrapping_add",
                        BinOp::Sub => "wrapping_sub",
                        _ => "wrapping_mul",
                    };
                    format!("(({l}).{method}({r}))")
                } else {
                    format!("(({l}) {} ({r}))", op.symbol())
                }
            }
            Expr::ArrayLit { elems, .. } => {
                let mut values = Vec::new();
                for elem in elems {
                    values.push(self.expr(elem)?);
                }
                format!(
                    "std::rc::Rc::new(std::cell::RefCell::new(vec![{}]))",
                    values.join(", ")
                )
            }
            Expr::Index { target, index } => {
                let target = self.expr(target)?;
                let index = self.expr(index)?;
                format!("uni__index(&({target}), {index})")
            }
            Expr::Field { target, field } => {
                let target = self.expr(target)?;
                format!("{{ let uni__value = ({target}).borrow().{field}.clone(); uni__value }}")
            }
            Expr::StructLit { name, fields, .. } => {
                let mut values = Vec::new();
                for (field, value) in fields {
                    values.push(format!("{field}: {}", self.expr(value)?));
                }
                format!(
                    "std::rc::Rc::new(std::cell::RefCell::new(Uni_{name} {{ {} }}))",
                    values.join(", ")
                )
            }
            Expr::EnumLit { enum_name, variant, args, .. } => {
                let mut values = Vec::new();
                for arg in args {
                    values.push(self.expr(arg)?);
                }
                if values.is_empty() {
                    format!(
                        "std::rc::Rc::new(std::cell::RefCell::new(Uni_{enum_name}::{variant}))"
                    )
                } else {
                    format!(
                        "std::rc::Rc::new(std::cell::RefCell::new(Uni_{enum_name}::{variant}({})))",
                        values.join(", ")
                    )
                }
            }
            Expr::Match { scrutinee, arms } => {
                let scrut_ty = self.scope.type_of(scrutinee, self.sigs)?;
                let scrut_value = self.expr(scrutinee)?;
                self.scope.push();
                let scrut_unique = self.scope.declare("__scrut", scrut_ty);
                let mut out = format!(
                    "{{ let {scrut_unique} = {scrut_value}; let uni__result = match &*{scrut_unique}.borrow() {{ "
                );
                for arm in arms {
                    self.scope.push();
                    let (pattern, clones) = self.rust_pattern(&arm.pattern);
                    out.push_str(&format!("{pattern} => {{ "));
                    for unique in &clones {
                        out.push_str(&format!("let {unique} = {unique}.clone(); "));
                    }
                    let arm_value = self.expr(&arm.expr)?;
                    self.scope.pop();
                    out.push_str(&format!("{arm_value} }} "));
                }
                out.push_str("}; uni__result }");
                self.scope.pop();
                out
            }
            Expr::Lambda { .. } | Expr::CallExpr { .. } => {
                return Err(crate::error::CompileError::new(
                    "internal error: closure was not lowered before this stage",
                ))
            }
            Expr::Call { name, args, .. } => {
                let mut values = Vec::new();
                for arg in args {
                    values.push(self.expr(arg)?);
                }
                match name.as_str() {
                    "len" => {
                        let arg_ty = self.scope.type_of(&args[0], self.sigs)?;
                        match arg_ty {
                            Type::Array(_) => {
                                format!(
                                    "{{ let uni__value = ({}) .borrow().len() as i64; uni__value }}",
                                    values[0]
                                )
                                .replace(" .borrow", ".borrow")
                            }
                            _ => format!("(({}) .len() as i64)", values[0])
                                .replace(" .len", ".len"),
                        }
                    }
                    "push" => format!(
                        "{{ let uni__target = {}; let uni__value = {}; uni__target.borrow_mut().push(uni__value); }}",
                        values[0], values[1]
                    ),
                    "pop" => format!("uni__pop(&({}))", values[0]),
                    "int" => format!("(({}) as i64)", values[0]),
                    "float" => format!("(({}) as f64)", values[0]),
                    "args" => "uni_stdlib_args()".to_string(),
                    "read_line" => "uni_stdlib_read_line()".to_string(),
                    "read_file" => format!("uni_stdlib_read_file({})", values[0]),
                    "write_file" => {
                        format!("uni_stdlib_write_file({}, {})", values[0], values[1])
                    }
                    "exit" => format!("uni_stdlib_exit({})", values[0]),
                    "parse_int" => format!("uni_stdlib_parse_int({})", values[0]),
                    "parse_float" => format!("uni_stdlib_parse_float({})", values[0]),
                    "to_string" => {
                        let arg_ty = self.scope.type_of(&args[0], self.sigs)?;
                        match arg_ty {
                            Type::Float => {
                                format!("uni_stdlib_to_string_float({})", values[0])
                            }
                            // i64/bool Display is "7"/"true"/"false";
                            // a string converts to itself.
                            _ => format!("(({}) .to_string())", values[0])
                                .replace(" .to_string", ".to_string"),
                        }
                    }
                    "substr" => format!(
                        "uni_stdlib_substr({}, {}, {})",
                        values[0], values[1], values[2]
                    ),
                    "char_at" => {
                        format!("uni_stdlib_char_at({}, {})", values[0], values[1])
                    }
                    "char_code" => {
                        format!("uni_stdlib_char_code({}, {})", values[0], values[1])
                    }
                    "from_char_code" => {
                        format!("uni_stdlib_from_char_code({})", values[0])
                    }
                    "sqrt" => format!("(({}) .sqrt())", values[0])
                        .replace(" .sqrt", ".sqrt"),
                    "pow" => format!("(({}) .powf({}))", values[0], values[1])
                        .replace(" .powf", ".powf"),
                    "floor" => format!("(({}) .floor())", values[0])
                        .replace(" .floor", ".floor"),
                    "ceil" => format!("(({}) .ceil())", values[0])
                        .replace(" .ceil", ".ceil"),
                    _ => format!("{}({})", fn_name(name), values.join(", ")),
                }
            }
        })
    }
}
