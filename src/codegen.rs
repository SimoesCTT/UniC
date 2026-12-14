use crate::ast::*;
use crate::bytecode;
use crate::checker::{self, Signatures};
use crate::error::{CompileError, Result};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Vm,
    C,
    JavaScript,
    Python,
    Rust,
    Wasm,
    X86,
}

impl Target {
    pub fn parse(name: &str) -> Result<Target> {
        match name.to_ascii_lowercase().as_str() {
            "vm" | "bytecode" => Ok(Target::Vm),
            "c" => Ok(Target::C),
            "js" | "javascript" => Ok(Target::JavaScript),
            "py" | "python" => Ok(Target::Python),
            "rs" | "rust" => Ok(Target::Rust),
            "wasm" | "wat" | "webassembly" => Ok(Target::Wasm),
            "x86" | "x86_64" | "x86-64" | "asm" | "assembly" => Ok(Target::X86),
            other => Err(CompileError::new(format!(
                "unknown target `{other}` (expected vm, c, js, python, rust, wasm or x86)"
            ))),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Target::Vm => "vm",
            Target::C => "c",
            Target::JavaScript => "js",
            Target::Python => "python",
            Target::Rust => "rust",
            Target::Wasm => "wasm",
            Target::X86 => "x86",
        }
    }
    pub fn extension(self) -> &'static str {
        match self {
            Target::Vm => "ubc",
            Target::C => "c",
            Target::JavaScript => "js",
            Target::Python => "py",
            Target::Rust => "rs",
            Target::Wasm => "wat",
            Target::X86 => "s",
        }
    }
    pub fn all() -> [Target; 7] {
        [
            Target::Vm,
            Target::C,
            Target::JavaScript,
            Target::Python,
            Target::Rust,
            Target::Wasm,
            Target::X86,
        ]
    }
}

pub fn generate(program: &Program, sigs: &Signatures, target: Target) -> Result<String> {
    checker::require_main(program)?;
    match target {
        Target::Vm => Ok(bytecode::compile(program)?.dump()),
        Target::C => crate::codegen_c::generate(program, sigs),
        Target::JavaScript => crate::codegen_js::generate(program, sigs),
        Target::Python => crate::codegen_python::generate(program, sigs),
        Target::Rust => crate::codegen_rust::generate(program, sigs),
        Target::Wasm => crate::codegen_wasm::generate(program, sigs),
        Target::X86 => crate::codegen_x86::generate(program, sigs),
    }
}

/// Lexical scopes mapping source names to unique generated names.
/// Renaming every variable (`x` -> `x_3`) makes shadowing work in
/// target languages without block scoping (Python) and avoids keyword
/// collisions in every target.
#[derive(Default)]
pub struct VarScope {
    scopes: Vec<HashMap<String, (String, Type)>>,
    counter: usize,
}

impl VarScope {
    pub fn new() -> Self {
        VarScope { scopes: vec![HashMap::new()], counter: 0 }
    }
    pub fn push(&mut self) {
        self.scopes.push(HashMap::new());
    }
    pub fn pop(&mut self) {
        self.scopes.pop();
    }
    pub fn declare(&mut self, name: &str, ty: Type) -> String {
        let unique = format!("{}_{}", sanitize(name), self.counter);
        self.counter += 1;
        self.scopes
            .last_mut()
            .expect("scope")
            .insert(name.to_string(), (unique.clone(), ty));
        unique
    }
    pub fn lookup(&self, name: &str) -> Option<(String, Type)> {
        for scope in self.scopes.iter().rev() {
            if let Some(found) = scope.get(name) {
                return Some(found.clone());
            }
        }
        None
    }
    pub fn lookup_name(&self, name: &str) -> Result<String> {
        self.lookup(name)
            .map(|(unique, _)| unique)
            .ok_or_else(|| CompileError::new(format!("undefined variable `{name}`")))
    }
    pub fn type_of(&self, expr: &Expr, sigs: &Signatures) -> Result<Type> {
        checker::expr_type(expr, sigs, &|name| self.lookup(name).map(|(_, ty)| ty))
    }
}

fn sanitize(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            out.push(c);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() || out.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) {
        out.insert(0, '_');
    }
    out
}

/// Generated function name. The prefix avoids collisions with target
/// language keywords and library functions (`main`, `printf`, ...).
pub fn fn_name(name: &str) -> String {
    format!("uni_{}", sanitize(name))
}

/// Payload bindings introduced by a pattern: (payload index, name, type),
/// excluding `_` placeholders.
pub fn pattern_bindings(
    pattern: &crate::ast::Pattern,
    sigs: &crate::checker::Signatures,
) -> Vec<(usize, String, crate::ast::Type)> {
    match pattern {
        crate::ast::Pattern::Wildcard => Vec::new(),
        crate::ast::Pattern::Variant { enum_name, variant, bindings } => {
            let def = sigs.enum_def(enum_name).expect("checked enum");
            let variant_def = def.variant(variant).expect("checked variant");
            bindings
                .iter()
                .enumerate()
                .filter(|(_, name)| *name != "_")
                .map(|(index, name)| {
                    (index, name.clone(), variant_def.fields[index].clone())
                })
                .collect()
        }
    }
}
