use std::process::ExitCode;
use unic::bytecode::{self, Value};
use unic::codegen::{self, Target};
use unic::{checker, compile_file, parser};

const HELP: &str = "\
UniC — a universal multi-target compiler in pure Rust (std only, zero dependencies)

USAGE:
    unic <command> [options] <file.uni>

COMMANDS:
    run <file> [-- <args>...]       Compile and run on the bytecode VM
                                    (args are visible via args())
    check <file>                    Parse and type-check only
    build <file> --target <target>  Generate code for a target
    build <file> --target all --out-dir <dir>
                                    Generate code for every target
    ast <file>                      Print the parsed (optimized) program
    bytecode <file>                 Print the bytecode listing
    help                            Show this help
    version                         Show version

TARGETS:
    vm (bytecode listing), c, js, python, rust, wasm (WAT), x86 (x86-64 asm)

OPTIONS:
    -o, --output <file>    Output file for build (default: stdout)
    --target <target>      Target for build
    --out-dir <dir>        Output directory for --target all
    --no-opt               Disable the optimizer

EXAMPLES:
    unic run examples/fib.uni
    unic build examples/fib.uni --target c -o fib.c
    unic build examples/fib.uni --target x86 -o fib.s
    unic build examples/fib.uni --target all --out-dir out/
";

fn main() -> ExitCode {
    // args_os + lossy decoding: an argument that is not valid
    // UTF-8 becomes U+FFFD replacement characters (visible via
    // args()) instead of panicking like std::env::args().
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    match run_cli(&args) {
        Ok(code) => ExitCode::from(code),
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::from(1)
        }
    }
}

fn run_cli(args: &[String]) -> Result<u8, String> {
    if args.is_empty() {
        print!("{HELP}");
        return Ok(0);
    }
    match args[0].as_str() {
        "help" | "--help" | "-h" => {
            print!("{HELP}");
            Ok(0)
        }
        "version" | "--version" | "-V" => {
            println!("unic {}", env!("CARGO_PKG_VERSION"));
            Ok(0)
        }
        "run" | "check" | "build" | "ast" | "bytecode" => {
            let command = args[0].clone();
            let mut file: Option<String> = None;
            let mut target: Option<String> = None;
            let mut output: Option<String> = None;
            let mut out_dir: Option<String> = None;
            let mut optimize = true;
            let mut program_args: Vec<String> = Vec::new();
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--target" => {
                        i += 1;
                        target = Some(
                            args.get(i)
                                .ok_or("--target needs a value (vm, c, js, python, rust, wasm, x86, all)")?
                                .clone(),
                        );
                    }
                    "-o" | "--output" => {
                        i += 1;
                        output = Some(args.get(i).ok_or("--output needs a file path")?.clone());
                    }
                    "--out-dir" => {
                        i += 1;
                        out_dir = Some(args.get(i).ok_or("--out-dir needs a directory")?.clone());
                    }
                    "--no-opt" => optimize = false,
                    "--" => {
                        program_args = args[i + 1..].to_vec();
                        break;
                    }
                    other if other.starts_with('-') => {
                        return Err(format!("unknown option `{other}` (see `unic help`)"));
                    }
                    other => {
                        if file.is_some() {
                            return Err(format!("unexpected extra argument `{other}`"));
                        }
                        file = Some(other.to_string());
                    }
                }
                i += 1;
            }
            let file = file.ok_or(format!("`unic {command}` needs a .uni file"))?;
            let program = compile_file(std::path::Path::new(&file), optimize)
                .map_err(|e| format!("{file}: {e}"))?;
            let sigs = checker::signatures(&program).map_err(|e| format!("{file}: {e}"))?;

            match command.as_str() {
                "check" => {
                    checker::require_main(&program).map_err(|e| format!("{file}: {e}"))?;
                    println!("{file}: ok ({} function(s))", program.functions.len());
                    Ok(0)
                }
                "ast" => {
                    print!("{}", parser::print_program(&program));
                    Ok(0)
                }
                "bytecode" => {
                    let bytecode =
                        bytecode::compile(&program).map_err(|e| format!("{file}: {e}"))?;
                    print!("{}", bytecode.dump());
                    Ok(0)
                }
                "run" => {
                    // Partial output is printed even when the
                    // program fails at runtime; the error itself
                    // goes to stderr (see main) with exit code 1.
                    let (output, result) =
                        bytecode::run_with_args_partial(&program, &sigs, program_args);
                    print!("{output}");
                    use std::io::Write;
                    let _ = std::io::stdout().flush();
                    let exit_value = result.map_err(|e| format!("{file}: {e}"))?;
                    match exit_value {
                        // Process exit codes wrap modulo 256
                        // (256 -> 0, -1 -> 255), matching the
                        // other targets' exit()/main handling.
                        Value::Int(code) => Ok(code.rem_euclid(256) as u8),
                        _ => Ok(0),
                    }
                }
                "build" => {
                    let target_name = target
                        .ok_or("`unic build` needs --target <vm|c|js|python|rust|wasm|x86|all>")?;
                    if target_name.eq_ignore_ascii_case("all") {
                        let dir = out_dir.ok_or("`--target all` needs --out-dir <dir>")?;
                        std::fs::create_dir_all(&dir)
                            .map_err(|e| format!("cannot create {dir}: {e}"))?;
                        let stem = std::path::Path::new(&file)
                            .file_stem()
                            .map(|s| s.to_string_lossy().to_string())
                            .unwrap_or_else(|| "program".to_string());
                        for target in Target::all() {
                            let generated = codegen::generate(&program, &sigs, target)
                                .map_err(|e| format!("{file}: {e}"))?;
                            let path = format!("{dir}/{stem}.{}", target.extension());
                            std::fs::write(&path, generated)
                                .map_err(|e| format!("cannot write {path}: {e}"))?;
                            println!("wrote {path}");
                        }
                        Ok(0)
                    } else {
                        let target =
                            Target::parse(&target_name).map_err(|e| e.to_string())?;
                        let generated = codegen::generate(&program, &sigs, target)
                            .map_err(|e| format!("{file}: {e}"))?;
                        match output {
                            Some(path) => {
                                std::fs::write(&path, generated)
                                    .map_err(|e| format!("cannot write {path}: {e}"))?;
                                println!("wrote {path}");
                            }
                            None => print!("{generated}"),
                        }
                        Ok(0)
                    }
                }
                _ => unreachable!(),
            }
        }
        other => Err(format!("unknown command `{other}` (see `unic help`)")),
    }
}
