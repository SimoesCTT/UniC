//! UniC — a universal multi-target compiler in pure Rust.
//!
//! "Pure Rust" means the compiler itself is written in Rust using only
//! the standard library: zero external crates, no FFI, no shelling out.
//! "Universal" means one source language (Uni) with a complete
//! front end (lexer, parser, type checker, optimizer) and many back
//! ends: a bytecode VM, C, JavaScript, Python, Rust, WebAssembly text
//! and x86-64 assembly. Every back end implements the whole language.
//!
//! Pipeline:
//!   source -> lexer -> parser -> AST -> type checker -> optimizer
//!          -> bytecode VM | C | JS | Python | Rust | WASM | x86-64

pub mod ast;
pub mod bytecode;
pub mod checker;
pub mod codegen;
pub mod codegen_c;
pub mod codegen_js;
pub mod codegen_python;
pub mod codegen_rust;
pub mod codegen_wasm;
pub mod codegen_x86;
pub mod error;
pub mod lexer;
pub mod modules;
pub mod optimizer;
pub mod parser;
pub mod stdlib;
pub mod transform;

pub use codegen::Target;
pub use error::{CompileError, Result};

/// Run compilation on a thread with a large stack. Several
/// passes recurse over the program: monomorphization recurses
/// once per nested generic instantiation (so a recursive generic
/// reaches its instantiation cap only after ~1,000 nested
/// rewrites), and the parser/checker recurse over nested
/// expressions and types. On a default 8 MiB main-thread stack,
/// especially in debug builds, that used to abort with a host
/// stack overflow instead of reporting the compiler's own error.
fn with_large_stack<T, F>(work: F) -> Result<T>
where
    T: Send,
    F: FnOnce() -> Result<T> + Send,
{
    std::thread::scope(|scope| {
        let spawned = std::thread::Builder::new()
            .name("unic-compile".to_string())
            .stack_size(256 * 1024 * 1024)
            .spawn_scoped(scope, work);
        match spawned {
            Ok(handle) => handle.join().unwrap_or_else(|_| {
                Err(CompileError::new("compiler thread panicked (compiler bug)"))
            }),
            Err(e) => Err(CompileError::new(format!(
                "cannot start compiler thread: {e}"
            ))),
        }
    })
}

fn compile_program_inner(program: ast::Program, optimize: bool) -> Result<ast::Program> {
    if !program.imports.is_empty() {
        return Err(CompileError::new(
            "program has imports; use compile_file so modules can be loaded from disk",
        ));
    }
    let mut program = transform::lower(program)?;
    checker::check(&mut program)?;
    if optimize {
        Ok(optimizer::optimize(&program))
    } else {
        Ok(program)
    }
}

/// Type-check and (optionally) optimize an already-parsed/linked program.
pub fn compile_program(program: ast::Program, optimize: bool) -> Result<ast::Program> {
    with_large_stack(move || compile_program_inner(program, optimize))
}

/// Parse, type-check and (optionally) optimize a single-file Uni
/// program. Programs with `import` need `compile_file`.
pub fn compile_source(source: &str, optimize: bool) -> Result<ast::Program> {
    let source = source.to_string();
    with_large_stack(move || {
        let program = parser::parse(&source)?;
        compile_program_inner(program, optimize)
    })
}

/// Reject a function definition that reuses a builtin name
/// (`len`, `sqrt`, ...) anywhere in the entry file or a module it
/// transitively imports.
///
/// This has to look at the files before module linking: linking
/// renames `fn len` in `math.uni` to the internal `math__len`, so
/// after linking it is indistinguishable from a user function
/// literally named `math__len`, and calls to `len(...)` would
/// silently keep using the builtin. Unreadable / unparseable files
/// are skipped here so the module loader reports its usual error.
fn reject_builtin_definitions(path: &std::path::Path) -> Result<()> {
    let mut stack = vec![path.to_path_buf()];
    let mut seen = std::collections::HashSet::new();
    while let Some(file) = stack.pop() {
        let Ok(canonical) = std::fs::canonicalize(&file) else {
            continue;
        };
        if !seen.insert(canonical.clone()) {
            continue;
        }
        let Ok(source) = std::fs::read_to_string(&canonical) else {
            continue;
        };
        let Ok(program) = parser::parse(&source) else {
            continue;
        };
        for f in &program.functions {
            if checker::is_builtin(&f.name) {
                return Err(CompileError::new(format!(
                    "{}: `{}` is a built-in function and cannot be redefined",
                    canonical.display(),
                    f.name
                )));
            }
        }
        if let Some(parent) = canonical.parent() {
            for import in &program.imports {
                if import != "std" && import != "std.uni" {
                    stack.push(parent.join(import));
                }
            }
        }
    }
    Ok(())
}

/// Load a Uni program from a file, resolving `import` declarations
/// transitively, then type-check and (optionally) optimize it.
pub fn compile_file(path: &std::path::Path, optimize: bool) -> Result<ast::Program> {
    let path = path.to_path_buf();
    with_large_stack(move || {
        reject_builtin_definitions(&path)?;
        let program = modules::load_program(&path)?;
        compile_program_inner(program, optimize)
    })
}

/// Compile a file (with imports) and run it on the bytecode VM.
pub fn run_file(path: &std::path::Path) -> Result<String> {
    run_file_with_args(path, Vec::new())
}

pub fn run_file_with_args(path: &std::path::Path, args: Vec<String>) -> Result<String> {
    let (output, result) = run_file_with_args_partial(path, args);
    result.map(|_| output)
}

/// Like `run_file_with_args`, but output printed before a runtime
/// error is preserved in the returned string (empty when the
/// program does not compile). The `Result` holds the exit value
/// (`exit(code)` / `main`'s return) or the error.
pub fn run_file_with_args_partial(
    path: &std::path::Path,
    args: Vec<String>,
) -> (String, Result<bytecode::Value>) {
    let program = match compile_file(path, true) {
        Ok(program) => program,
        Err(e) => return (String::new(), Err(e)),
    };
    let sigs = match checker::signatures(&program) {
        Ok(sigs) => sigs,
        Err(e) => return (String::new(), Err(e)),
    };
    bytecode::run_with_args_partial(&program, &sigs, args)
}

/// Compile a file (with imports) to the given target.
pub fn generate_file(path: &std::path::Path, target: Target) -> Result<String> {
    let program = compile_file(path, true)?;
    let sigs = checker::signatures(&program)?;
    codegen::generate(&program, &sigs, target)
}

/// Compile and run a program on the bytecode VM.
/// Returns everything the program printed.
pub fn run_source(source: &str) -> Result<String> {
    let (output, result) = run_source_partial(source);
    result.map(|_| output)
}

/// Like `run_source`, but output printed before a runtime error
/// is preserved in the returned string (empty when the program
/// does not compile). The `Result` holds the exit value
/// (`exit(code)` / `main`'s return) or the error.
pub fn run_source_partial(source: &str) -> (String, Result<bytecode::Value>) {
    let program = match compile_source(source, true) {
        Ok(program) => program,
        Err(e) => return (String::new(), Err(e)),
    };
    let sigs = match checker::signatures(&program) {
        Ok(sigs) => sigs,
        Err(e) => return (String::new(), Err(e)),
    };
    bytecode::run_with_args_partial(&program, &sigs, Vec::new())
}

/// Compile a program to the given target, returning the generated
/// source / assembly / bytecode listing as text.
pub fn generate_source(source: &str, target: Target) -> Result<String> {
    let program = compile_source(source, true)?;
    let sigs = checker::signatures(&program)?;
    codegen::generate(&program, &sigs, target)
}
