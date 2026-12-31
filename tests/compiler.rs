use unic::{generate_source, run_source, Target};

#[test]
fn runs_fibonacci() {
    let out = run_source(include_str!("../examples/fib.uni")).unwrap();
    assert_eq!(
        out,
        "0\n1\n1\n2\n3\n5\n8\n13\n21\n34\n55\n89\n144\n233\n377\n"
    );
}

#[test]
fn runs_fizzbuzz() {
    let out = run_source(include_str!("../examples/fizzbuzz.uni")).unwrap();
    assert!(out.starts_with("1\n2\nFizz\n4\nBuzz\nFizz\n"));
    assert!(out.contains("FizzBuzz\n"));
}

#[test]
fn runs_hello_with_strings() {
    let out = run_source(include_str!("../examples/hello.uni")).unwrap();
    assert_eq!(out, "Hello, world!\nlen of that greeting:\n13\n");
}

#[test]
fn runs_primes_with_break_and_continue() {
    let out = run_source(include_str!("../examples/primes.uni")).unwrap();
    assert_eq!(out, "2\n3\n5\n7\n11\n13\n17\n19\n23\n29\ncount:\n10\n");
}

#[test]
fn short_circuit_avoids_division_by_zero() {
    let out = run_source(
        "fn main() -> int {
             let x = 0;
             print(x != 0 && 10 / x > 1);
             print(x == 0 || 10 / x > 1);
             return 0;
         }",
    )
    .unwrap();
    assert_eq!(out, "false\ntrue\n");
}

#[test]
fn shadowing_and_scopes() {
    let out = run_source(
        "fn main() -> int {
             let x = 1;
             { let x = 2; print(x); }
             print(x);
             return 0;
         }",
    )
    .unwrap();
    assert_eq!(out, "2\n1\n");
}

#[test]
fn division_by_zero_is_a_runtime_error() {
    let result = run_source("fn main() -> int { let x = 0; print(1 / x); return 0; }");
    assert!(result.is_err());
}

#[test]
fn type_errors_are_rejected() {
    assert!(run_source("fn main() -> int { return true; }").is_err());
    assert!(run_source("fn main() -> int { let x = 1; x = 2; return x; }").is_err());
    assert!(run_source("fn main() -> int { return missing(); }").is_err());
    assert!(run_source("fn main() -> int { if 1 { return 1; } return 0; }").is_err());
}

#[test]
fn every_target_generates_code() {
    let source = include_str!("../examples/fib.uni");
    for target in Target::all() {
        let generated = generate_source(source, target)
            .unwrap_or_else(|e| panic!("target {} failed: {e}", target.name()));
        assert!(!generated.is_empty(), "target {} generated nothing", target.name());
    }
    // Spot-check each back end mentions the fib function in its own way.
    assert!(generate_source(source, Target::C).unwrap().contains("uni_fib"));
    assert!(generate_source(source, Target::JavaScript).unwrap().contains("function uni_fib"));
    assert!(generate_source(source, Target::Python).unwrap().contains("def uni_fib"));
    assert!(generate_source(source, Target::Rust).unwrap().contains("fn uni_fib"));
    assert!(generate_source(source, Target::Wasm).unwrap().contains("(module"));
    assert!(generate_source(source, Target::X86).unwrap().contains("uni_fib:"));
    assert!(generate_source(source, Target::Vm).unwrap().contains("CALL fib"));
}

#[test]
fn arrays_push_pop_index_and_alias() {
    let out = run_source(
        "fn main() -> int {
             let a = [10, 20, 30];
             push(a, 40);
             let alias = a;
             alias[0] = 5;
             print(len(a));
             print(a[0] + pop(a));
             print(len(a));
             return 0;
         }",
    )
    .unwrap();
    assert_eq!(out, "4\n45\n3\n");
}

#[test]
fn structs_fields_and_arrays_of_structs() {
    let out = run_source(
        "struct Point { x: int, y: int }
         fn main() -> int {
             let points: Point[] = [];
             push(points, Point { x: 1, y: 2 });
             push(points, Point { x: 3, y: 4 });
             let mut total = 0;
             for p in points {
                 p.x = p.x * 10;
                 total = total + p.x + p.y;
             }
             print(total);
             print(points[0].x);
             return 0;
         }",
    )
    .unwrap();
    assert_eq!(out, "46\n10\n");
}

#[test]
fn foreach_iterates_a_snapshot() {
    let out = run_source(
        "fn main() -> int {
             let a = [1, 2, 3];
             let mut seen = 0;
             for v in a {
                 push(a, v);
                 seen = seen + 1;
             }
             print(seen);
             print(len(a));
             return 0;
         }",
    )
    .unwrap();
    assert_eq!(out, "3\n6\n");
}

#[test]
fn out_of_bounds_is_a_runtime_error() {
    let result = run_source(
        "fn main() -> int { let a = [1]; print(a[9]); return 0; }",
    );
    assert!(result.is_err());
}

#[test]
fn every_target_generates_arrays_and_structs() {
    let source = "struct Point { x: int, y: int }
                  fn main() -> int {
                      let points = [Point { x: 1, y: 2 }];
                      push(points, Point { x: 3, y: 4 });
                      print(points[1].x);
                      return 0;
                  }";
    for target in [
        Target::C,
        Target::JavaScript,
        Target::Python,
        Target::Rust,
        Target::Wasm,
        Target::X86,
    ] {
        let generated = generate_source(source, target)
            .unwrap_or_else(|e| panic!("{target:?} generation failed: {e}"));
        assert!(!generated.is_empty());
    }
}

#[test]
fn enums_and_match_expression() {
    let out = run_source(
        "enum Shape { Circle(int), Rect(int, int), Unit }
         fn area(shape: Shape) -> int {
             return match shape {
                 Shape::Circle(r) => 3 * r * r,
                 Shape::Rect(w, h) => w * h,
                 Shape::Unit => 1
             };
         }
         fn main() -> int {
             print(area(Shape::Circle(2)));
             print(area(Shape::Rect(3, 4)));
             print(area(Shape::Unit));
             return 0;
         }",
    )
    .unwrap();
    assert_eq!(out, "12\n12\n1\n");
}

#[test]
fn recursive_enum_and_match_statement() {
    let out = run_source(
        "enum List { Nil, Cons(int, List) }
         fn sum(list: List) -> int {
             match list {
                 List::Nil => { return 0; }
                 List::Cons(head, tail) => { return head + sum(tail); }
             }
         }
         fn main() -> int {
             print(sum(List::Cons(1, List::Cons(2, List::Nil))));
             return 0;
         }",
    )
    .unwrap();
    assert_eq!(out, "3\n");
}

#[test]
fn non_exhaustive_match_is_rejected() {
    let result = run_source(
        "enum Maybe { Some(int), None }
         fn main() -> int {
             let value = Maybe::None;
             print(match value { Maybe::Some(v) => v });
             return 0;
         }",
    );
    assert!(result.is_err());
}

#[test]
fn every_target_generates_enums_and_match() {
    let source = "enum Shape { Circle(int), Unit }
                  fn main() -> int {
                      let shape = Shape::Circle(2);
                      print(match shape {
                          Shape::Circle(r) => r,
                          Shape::Unit => 0
                      });
                      return 0;
                  }";
    for target in [
        Target::C,
        Target::JavaScript,
        Target::Python,
        Target::Rust,
        Target::Wasm,
        Target::X86,
    ] {
        let generated = generate_source(source, target)
            .unwrap_or_else(|e| panic!("{target:?} generation failed: {e}"));
        assert!(!generated.is_empty());
    }
}

fn write_temp_module(dir: &std::path::Path, name: &str, source: &str) {
    std::fs::write(dir.join(name), source).unwrap();
}

#[test]
fn modules_import_qualified_names_and_visibility() {
    let dir = std::env::temp_dir().join(format!("unic-modules-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    write_temp_module(
        &dir,
        "math.uni",
        "fn double(n: int) -> int { return n * 2; }
         pub fn quadruple(n: int) -> int { return double(double(n)); }",
    );
    write_temp_module(
        &dir,
        "shapes.uni",
        "import \"math.uni\";
         pub enum Shape { Circle(int), Unit }
         pub fn area(shape: Shape) -> int {
             return match shape {
                 Shape::Circle(r) => 3 * math::quadruple(r),
                 Shape::Unit => 1
             };
         }",
    );
    write_temp_module(
        &dir,
        "main.uni",
        "import \"math.uni\";
         import \"shapes.uni\";
         fn main() -> int {
             print(math::quadruple(3));
             print(shapes::area(shapes::Shape::Circle(2)));
             return 0;
         }",
    );
    let out = unic::run_file(&dir.join("main.uni")).unwrap();
    assert_eq!(out, "12\n24\n");

    // Private items are not visible to importers.
    write_temp_module(
        &dir,
        "main.uni",
        "import \"math.uni\";
         fn main() -> int { print(math::double(3)); return 0; }",
    );
    assert!(unic::run_file(&dir.join("main.uni")).is_err());

    // Import cycles are rejected.
    write_temp_module(&dir, "a.uni", "import \"b.uni\"; pub fn a() -> int { return 1; }");
    write_temp_module(&dir, "b.uni", "import \"a.uni\"; pub fn b() -> int { return 2; }");
    write_temp_module(
        &dir,
        "main.uni",
        "import \"a.uni\"; fn main() -> int { return a::a(); }",
    );
    assert!(unic::run_file(&dir.join("main.uni")).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn integer_arithmetic_wraps_including_int64_min_div_neg_one() {
    let out = run_source(
        "fn id(x: int) -> int { return x; }
         fn main() -> int {
             let min = id(-9223372036854775807 - 1);
             let max = id(9223372036854775807);
             print(max + 1);
             print(min - 1);
             print(-min);
             print(min / -1);
             print(min % -1);
             return 0;
         }",
    )
    .unwrap();
    assert_eq!(
        out,
        "-9223372036854775808\n9223372036854775807\n-9223372036854775808\n-9223372036854775808\n0\n"
    );
}

#[test]
fn float_division_by_zero_is_ieee_and_int_conversion_saturates() {
    let out = run_source(
        "fn id(x: float) -> float { return x; }
         fn main() -> int {
             let inf = id(1.0) / id(0.0);
             let nan = id(0.0) / id(0.0);
             print(inf > 1e308);
             print(nan == nan);
             print(nan != nan);
             print(int(inf));
             print(int(-inf));
             print(int(nan));
             print(int(id(1e30)));
             print(int(id(-1e30)));
             return 0;
         }",
    )
    .unwrap();
    assert_eq!(
        out,
        "true\nfalse\ntrue\n9223372036854775807\n-9223372036854775808\n0\n9223372036854775807\n-9223372036854775808\n"
    );
}

#[test]
fn semantics_example_runs() {
    let out = run_source(include_str!("../examples/semantics.uni")).unwrap();
    assert!(out.starts_with("-9223372036854775808\n9223372036854775807\n"));
    assert!(out.ends_with("1\n2\n3\n6\n10\n20\n30\n4\n5\n9\n"));
}

#[test]
fn c_target_sequences_evaluation_left_to_right() {
    // C leaves argument/operand evaluation order unspecified; Uni
    // specifies left-to-right, so the C back end must sequence
    // multi-part expressions through temporaries in source order
    // (the semantics example checks the observable output on every
    // target via scripts/test_backends.sh).
    let source = "fn trace(x: int) -> int { print(x); return x; }
                  fn add3(a: int, b: int, c: int) -> int { return a + b + c; }
                  fn main() -> int {
                      print(add3(trace(1), trace(2), trace(3)));
                      print(trace(10) + trace(20));
                      return 0;
                  }";
    let c = generate_source(source, Target::C).unwrap();
    let first = c.find("__uni_seq_").expect("sequenced temporaries");
    let seq = &c[first..];
    let one = seq.find("uni_trace(INT64_C(1))").unwrap();
    let two = seq.find("uni_trace(INT64_C(2))").unwrap();
    let three = seq.find("uni_trace(INT64_C(3))").unwrap();
    assert!(one < two && two < three, "arguments not sequenced in order:\n{c}");
    // Short-circuit operators must not sequence the right operand
    // eagerly: it stays behind the conditional operator.
    let c = generate_source(
        "fn main() -> int { let x = 0; print(x != 0 && 10 / x > 1); return 0; }",
        Target::C,
    )
    .unwrap();
    assert!(c.contains("&&"), "short-circuit && lost:\n{c}");
}

#[test]
fn every_target_emits_wrapping_and_ieee_helpers() {
    // Constant-folded 1.0 / 0.0 becomes an Infinity literal in the
    // checked AST; each back end must spell it (and the wrapping
    // int helpers) in a way its own language accepts.
    let source = "fn id(x: int) -> int { return x; }
                  fn main() -> int {
                      let min = id(-9223372036854775807 - 1);
                      print(min / -1);
                      print(1.0 / 0.0 > 0.0);
                      print(int(1.0 / 0.0));
                      return 0;
                  }";
    let c = generate_source(source, Target::C).unwrap();
    assert!(c.contains("uni_idiv"), "C: {c}");
    assert!(c.contains("uni_bits_to_f64"), "C: {c}");
    let js = generate_source(source, Target::JavaScript).unwrap();
    assert!(js.contains("uni_wrap"), "JS: {js}");
    assert!(js.contains("uni_f2i"), "JS: {js}");
    let py = generate_source(source, Target::Python).unwrap();
    assert!(py.contains("uni_fdiv"), "Python: {py}");
    assert!(py.contains("float(\"inf\")"), "Python: {py}");
    let rs = generate_source(source, Target::Rust).unwrap();
    assert!(rs.contains("wrapping_div"), "Rust: {rs}");
    assert!(rs.contains("f64::INFINITY"), "Rust: {rs}");
    let wasm = generate_source(source, Target::Wasm).unwrap();
    assert!(wasm.contains("call $uni_idiv"), "WASM: {wasm}");
    assert!(wasm.contains("i64.trunc_sat_f64_s"), "WASM: {wasm}");
    let x86 = generate_source(source, Target::X86).unwrap();
    assert!(x86.contains("idiv_normal"), "x86: {x86}");
    assert!(x86.contains("f2i_nan"), "x86: {x86}");
}

#[test]
fn generics_monomorphize() {
    let out = run_source(
        "struct Pair<T, U> { first: T, second: U }
         enum Option<T> { Some(T), None }
         fn swap<T, U>(p: Pair<T, U>) -> Pair<U, T> {
             return Pair { first: p.second, second: p.first };
         }
         fn unwrap_or<T>(opt: Option<T>, fallback: T) -> T {
             return match opt { Option::Some(v) => v, Option::None => fallback };
         }
         fn main() -> int {
             let q = swap(Pair { first: 1, second: \"one\" });
             print(q.first);
             print(q.second);
             let none: Option<int> = Option::None;
             print(unwrap_or(none, 99));
             return 0;
         }",
    )
    .unwrap();
    assert_eq!(out, "one\n1\n99\n");
}

#[test]
fn closures_capture_and_dispatch() {
    let out = run_source(
        "fn apply(f: fn(int) -> int, x: int) -> int { return f(x); }
         fn double(n: int) -> int { return n * 2; }
         fn make_adder(n: int) -> fn(int) -> int {
             return fn(x: int) -> int { return x + n; };
         }
         fn main() -> int {
             print(apply(double, 21));
             let add5 = make_adder(5);
             print(add5(10));
             let mut counter = 0;
             let inc = fn() -> int { counter = counter + 1; return counter; };
             print(inc());
             print(inc());
             return 0;
         }",
    )
    .unwrap();
    assert_eq!(out, "42\n15\n1\n2\n");
}

#[test]
fn stdlib_and_builtins() {
    let dir = std::env::temp_dir().join(format!("unic-std-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("main.uni"),
        "import \"std\";
         fn main() -> int {
             print(std::upper(\"hello\"));
             print(std::join(std::split(\"a,b,c\", \",\"), \"-\"));
             let xs = [3, 1, 2];
             std::sort_ints(xs);
             print(std::sum_ints(std::map(xs, fn(x: int) -> int => x * 2)));
             print(parse_int(\"42\") + 1);
             let a = args();
             print(len(a));
             print(a[0]);
             return 0;
         }",
    )
    .unwrap();
    let out = unic::run_file_with_args(&dir.join("main.uni"), vec!["hello".to_string()]).unwrap();
    assert_eq!(out, "HELLO\na-b-c\n12\n43\n1\nhello\n");
    let _ = std::fs::remove_dir_all(&dir);
}

fn temp_test_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("unic-{name}-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run_cli(
    dir: &std::path::Path,
    source: &str,
    args: &[std::ffi::OsString],
    stdin: &[u8],
) -> std::process::Output {
    use std::io::Write;
    let file = dir.join("main.uni");
    std::fs::write(&file, source).unwrap();
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_unic"))
        .arg("run")
        .arg(&file)
        .arg("--")
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(stdin).unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn partial_output_is_preserved_on_runtime_error() {
    let (output, result) = unic::run_source_partial(
        "fn main() -> int { print(\"before\"); print(1 / 0); return 0; }",
    );
    assert_eq!(output, "before\n");
    let err = result.unwrap_err().to_string();
    assert!(err.contains("division by zero"), "err: {err}");
    // The legacy API still reports the error.
    assert!(run_source("fn main() -> int { print(1 / 0); return 0; }").is_err());
}

#[test]
fn cli_partial_output_and_exit_codes_wrap_modulo_256() {
    let dir = temp_test_dir("cli-exit");

    // Printed output reaches stdout, the error goes to stderr, rc 1.
    let out = run_cli(
        &dir,
        "fn main() -> int { print(\"before\"); print(1 / 0); return 0; }",
        &[],
        b"",
    );
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "before\n");
    assert!(
        String::from_utf8(out.stderr).unwrap().contains("division by zero"),
        "stderr should carry the runtime error"
    );

    // exit() and main's return wrap modulo 256, not clamp.
    for (source, expected) in [
        ("fn main() -> int { exit(256); return 0; }", 0),
        ("fn main() -> int { exit(0 - 1); return 0; }", 255),
        ("fn main() -> int { exit(257); return 0; }", 1),
        ("fn main() -> int { return 256; }", 0),
        ("fn main() -> int { return 0 - 1; }", 255),
        ("fn main() -> int { return 42; }", 42),
    ] {
        let out = run_cli(&dir, source, &[], b"");
        assert_eq!(out.status.code(), Some(expected), "source: {source}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn cli_invalid_utf8_is_lossy_in_args_read_line_and_read_file() {
    use std::os::unix::ffi::OsStringExt;
    let dir = temp_test_dir("cli-utf8");
    let data = dir.join("data.bin");
    std::fs::write(&data, b"X\xffY").unwrap();
    let source = "fn main() -> int {
             let a = args();
             print(a[0]);
             print(len(a[0]));
             let line = read_line();
             print(line);
             print(len(line));
             print(len(read_line()));
             print(read_file(a[1]));
             return 0;
         }";
    let args = vec![
        std::ffi::OsString::from_vec(vec![0xff, 0xfe]),
        data.clone().into_os_string(),
    ];
    // Invalid bytes in the argument, in the stdin line (with the
    // \r\n stripped), and in the file all become U+FFFD; the
    // second read_line is at EOF and yields "".
    let out = run_cli(&dir, source, &args, b"A\xffB\r\n");
    assert_eq!(out.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "\u{fffd}\u{fffd}\n6\nA\u{fffd}B\n5\n0\nX\u{fffd}Y\n"
    );

    // A final line without a trailing newline is still returned.
    let out = run_cli(&dir, source, &args, b"Z\xff");
    assert_eq!(out.status.code(), Some(0));
    assert!(String::from_utf8(out.stdout).unwrap().contains("Z\u{fffd}\n4\n0\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn deep_recursion_is_a_clean_error_not_a_stack_overflow() {
    let (output, result) = unic::run_source_partial(
        "fn f(n: int) -> int { return f(n + 1); }
         fn main() -> int { print(\"before\"); print(f(0)); return 0; }",
    );
    assert_eq!(output, "before\n");
    let err = result.unwrap_err().to_string();
    assert!(err.contains("maximum call depth"), "err: {err}");

    // Recursion close to the documented limit still works.
    let out = run_source(
        "fn f(n: int) -> int { if n == 0 { return 0; } return f(n - 1); }
         fn main() -> int { print(f(9000)); return 0; }",
    )
    .unwrap();
    assert_eq!(out, "0\n");
}

#[test]
fn redefining_a_builtin_is_a_compile_error() {
    for name in [
        "len", "push", "pop", "int", "float", "args", "read_line", "read_file",
        "write_file", "exit", "parse_int", "parse_float", "to_string", "substr",
        "char_at", "char_code", "from_char_code", "sqrt", "pow", "floor", "ceil",
    ] {
        let source =
            format!("fn {name}(x: int) -> int {{ return x; }} fn main() -> int {{ return 0; }}");
        let err = run_source(&source).unwrap_err().to_string();
        assert!(err.contains("built-in"), "{name}: {err}");
    }
    // Generic definitions count too, even when never instantiated.
    assert!(run_source(
        "fn len<T>(x: T) -> int { return 42; } fn main() -> int { return 0; }"
    )
    .is_err());
    // A name that merely ends with a builtin name is fine.
    let out = run_source(
        "fn my__len(s: string) -> int { return 42; }
         fn main() -> int { print(my__len(\"hi\")); print(len(\"hi\")); return 0; }",
    )
    .unwrap();
    assert_eq!(out, "42\n2\n");

    // In a file (where linking would rename it out of sight), and
    // in an imported module used through its qualified name.
    let dir = temp_test_dir("builtin-file");
    std::fs::write(
        dir.join("main.uni"),
        "fn len(s: string) -> int { return 42; }
         fn main() -> int { print(len(\"hi\")); return 0; }",
    )
    .unwrap();
    let err = unic::run_file(&dir.join("main.uni")).unwrap_err().to_string();
    assert!(err.contains("built-in"), "err: {err}");
    std::fs::write(
        dir.join("math.uni"),
        "pub fn len(s: string) -> int { return 42; }",
    )
    .unwrap();
    std::fs::write(
        dir.join("main.uni"),
        "import \"math.uni\";
         fn main() -> int { print(math::len(\"hi\")); return 0; }",
    )
    .unwrap();
    let err = unic::run_file(&dir.join("main.uni")).unwrap_err().to_string();
    assert!(err.contains("built-in"), "err: {err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn duplicate_type_parameters_are_rejected() {
    for source in [
        "fn f<T, T>(x: T) -> T { return x; } fn main() -> int { print(f(1)); return 0; }",
        "struct S<T, T> { a: T } fn main() -> int { let s = S { a: 1 }; print(s.a); return 0; }",
        "enum E<T, T> { V(T) } fn main() -> int { print(1); return 0; }",
        // Even when the generic definition is never used.
        "struct S<T, T> { a: T } fn main() -> int { print(1); return 0; }",
    ] {
        let err = run_source(source).unwrap_err().to_string();
        assert!(err.contains("duplicate type parameter"), "{source}: {err}");
    }
}

#[test]
fn unused_generic_templates_are_validated() {
    // Errors that do not depend on the type arguments are reported
    // even when the generic definition is never instantiated (and
    // is therefore dropped before the checker runs).
    for (source, needle) in [
        (
            "struct Box<T> { value: Missing } fn main() -> int { return 0; }",
            "unknown type `Missing`",
        ),
        (
            "enum E<T> { V(T), V(int) } fn main() -> int { return 0; }",
            "duplicate variant `V`",
        ),
        (
            "struct S<T> { a: T, a: int } fn main() -> int { return 0; }",
            "duplicate field `a`",
        ),
        (
            "fn f<T>(x: T, x: int) -> int { return 0; } fn main() -> int { return 0; }",
            "duplicate parameter `x`",
        ),
        (
            "fn f<T>(x: Pair<T>) -> int { return 0; } \
             struct Pair<A, B> { first: A, second: B } \
             fn main() -> int { return 0; }",
            "takes 2 type argument(s), got 1",
        ),
        (
            "fn f<T>(x: T) -> int { return nosuchvar; } fn main() -> int { return 0; }",
            "undefined variable `nosuchvar`",
        ),
        (
            "fn f<T>(x: T) -> int { nosuchvar = 1; return 0; } \
             fn main() -> int { return 0; }",
            "assignment to undefined variable `nosuchvar`",
        ),
        (
            "fn f<T>(x: T) -> int { return nosuchfn(x); } fn main() -> int { return 0; }",
            "undefined function `nosuchfn`",
        ),
        (
            "fn g(a: int) -> int { return a; } \
             fn f<T>(x: T) -> int { return g(1, 2); } fn main() -> int { return 0; }",
            "function `g` takes 1 argument(s), got 2",
        ),
        (
            "fn f<T>(x: T) -> int { return len(x, x); } fn main() -> int { return 0; }",
            "`len` takes 1 argument(s), got 2",
        ),
        (
            "struct P { x: int, y: int } \
             fn f<T>(v: T) -> int { let p = P { x: 1, z: 2 }; return p.x; } \
             fn main() -> int { return 0; }",
            "struct `P` has no field `z`",
        ),
        (
            "struct P { x: int, y: int } \
             fn f<T>(v: T) -> int { let p = P { x: 1 }; return p.x; } \
             fn main() -> int { return 0; }",
            "missing field `y`",
        ),
        (
            "enum E { V(int) } \
             fn f<T>(v: T) -> int { let e = E::W(1); return 0; } \
             fn main() -> int { return 0; }",
            "enum `E` has no variant `W`",
        ),
        (
            "enum E { V(int, int) } \
             fn f<T>(v: E) -> int { return match v { E::V(a) => a }; } \
             fn main() -> int { return 0; }",
            "binds 1 value(s)",
        ),
        (
            "fn f<T>(x: T) -> int { break; return 0; } fn main() -> int { return 0; }",
            "`break` outside of a loop",
        ),
        (
            "fn f<T>(x: T) -> int { let g = fn(y: Missing) -> int { return 0; }; return 0; } \
             fn main() -> int { return 0; }",
            "unknown type `Missing`",
        ),
    ] {
        let err = run_source(source).unwrap_err().to_string();
        assert!(err.contains(needle), "{source}: {err}");
    }

    // Templates that are valid for some type arguments must not be
    // rejected just because they would fail at others, and unused
    // valid templates still compile and are dropped.
    let out = run_source(
        "fn as_string<T>(x: T) -> string { return x; }
         fn plus_one<T>(x: T) -> int { return x + 1; }
         struct Box<T> { value: T }
         fn main() -> int { print(42); return 0; }",
    )
    .unwrap();
    assert_eq!(out, "42\n");

    // Used templates keep working, including closure-variable calls
    // and named functions passed as values inside a template.
    let out = run_source(
        "fn double(n: int) -> int { return n * 2; }
         fn apply<T>(f: fn(T) -> T, x: T) -> T { return f(x); }
         fn main() -> int { print(apply(double, 21)); return 0; }",
    )
    .unwrap();
    assert_eq!(out, "42\n");
}

#[test]
fn wrong_number_of_type_arguments_in_expressions_is_rejected() {
    for source in [
        // Extra (and missing) type arguments in expression position.
        "fn id<T>(x: T) -> T { return x; }
         fn main() -> int { print(id::<int, string>(1)); return 0; }",
        "fn pair<T, U>(x: T, y: U) -> T { return x; }
         fn main() -> int { print(pair::<int>(1, \"s\")); return 0; }",
        "enum Option<T> { Some(T), None }
         fn main() -> int { let o = Option<int, string>::None; print(1); return 0; }",
        "struct Pair<T, U> { first: T, second: U }
         fn main() -> int {
             let p = Pair<int, string, bool> { first: 1, second: \"x\" };
             print(p.first);
             return 0;
         }",
        // Type arguments on non-generic items and builtins.
        "fn id(x: int) -> int { return x; }
         fn main() -> int { print(id::<int>(1)); return 0; }",
        "struct P { x: int }
         fn main() -> int { let p = P<int> { x: 1 }; print(p.x); return 0; }",
        "enum E { V(int) }
         fn main() -> int { let e = E<int>::V(1); print(1); return 0; }",
        "fn main() -> int { print(len::<int>(\"hi\")); return 0; }",
    ] {
        assert!(run_source(source).is_err(), "should reject: {source}");
    }
    // The exact number is accepted everywhere.
    let out = run_source(
        "fn id<T>(x: T) -> T { return x; }
         enum Option<T> { Some(T), None }
         struct Pair<T, U> { first: T, second: U }
         fn main() -> int {
             print(id::<int>(1));
             let o = Option<int>::Some(2);
             print(match o { Option::Some(v) => v, Option::None => 0 });
             let p = Pair<int, string> { first: 3, second: \"s\" };
             print(p.first);
             return 0;
         }",
    )
    .unwrap();
    assert_eq!(out, "1\n2\n3\n");
}

#[test]
fn assigning_to_an_immutable_capture_is_rejected() {
    for source in [
        // let without mut
        "fn main() -> int {
             let x = 1;
             let f = fn() -> int { x = 2; return x; };
             print(f());
             return 0;
         }",
        // function parameter
        "fn g(n: int) -> int {
             let f = fn() -> int { n = 2; return n; };
             return f();
         }
         fn main() -> int { print(g(1)); return 0; }",
        // for / for-each variables
        "fn main() -> int {
             for i in 0..2 {
                 let f = fn() -> int { i = 9; return i; };
                 print(f());
             }
             return 0;
         }",
        "fn main() -> int {
             for v in [1, 2] {
                 let f = fn() -> int { v = 9; return v; };
                 print(f());
             }
             return 0;
         }",
        // match binding
        "enum E { V(int) }
         fn main() -> int {
             let e = E::V(1);
             match e {
                 E::V(v) => {
                     let f = fn() -> int { v = 9; return v; };
                     print(f());
                 }
             }
             return 0;
         }",
        // lambda parameter captured by a nested lambda
        "fn main() -> int {
             let f = fn(x: int) -> int {
                 let g = fn() -> int { x = 9; return x; };
                 return g();
             };
             print(f(1));
             return 0;
         }",
    ] {
        let err = run_source(source).unwrap_err().to_string();
        assert!(err.contains("immutable"), "{source}: {err}");
    }

    // A `let mut` capture can be assigned and persists across calls.
    let out = run_source(
        "fn main() -> int {
             let mut counter = 0;
             let inc = fn() -> int { counter = counter + 1; return counter; };
             print(inc());
             print(inc());
             print(inc());
             return 0;
         }",
    )
    .unwrap();
    assert_eq!(out, "1\n2\n3\n");

    // Shadowing with `let mut` inside the closure is fine, as is
    // field mutation through an immutable binding.
    let out = run_source(
        "struct P { x: int }
         fn main() -> int {
             let x = 1;
             let f = fn() -> int { let mut x = 2; x = 3; return x; };
             print(f());
             print(x);
             let p = P { x: 1 };
             let g = fn() -> int { p.x = 2; return p.x; };
             print(g());
             print(p.x);
             return 0;
         }",
    )
    .unwrap();
    assert_eq!(out, "3\n1\n2\n2\n");
}

#[test]
fn recursive_generic_instantiation_errors_cleanly() {
    // Doubling: each instantiation is twice the size of the last,
    // so a plain instantiation-count cap would run out of memory.
    let err = run_source(
        "struct Pair<T, U> { first: T, second: U }
         fn f<T>(x: T) -> int { return f(Pair { first: x, second: x }); }
         fn main() -> int { print(f(1)); return 0; }",
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("too large"), "err: {err}");

    // Linear growth hits a cap as a clean error too.
    let err = run_source(
        "enum Option<T> { Some(T), None }
         fn f<T>(x: T) -> int { return f(Option::Some(x)); }
         fn main() -> int { print(f(1)); return 0; }",
    )
    .unwrap_err()
    .to_string();
    assert!(
        err.contains("too large") || err.contains("too many"),
        "err: {err}"
    );
}

#[test]
fn deeply_nested_generic_types_compile() {
    // Depth 25 used to take exponential compile time because each
    // nesting level rewrote the inner expression twice.
    let depth = 25;
    let mut ty = "int".to_string();
    let mut expr = "1".to_string();
    for _ in 0..depth {
        ty = format!("Option<{ty}>");
        expr = format!("Option::Some({expr})");
    }
    let annotated = format!(
        "enum Option<T> {{ Some(T), None }}
         fn main() -> int {{ let x: {ty} = {expr}; print(1); return 0; }}"
    );
    assert_eq!(run_source(&annotated).unwrap(), "1\n");
    let unannotated = format!(
        "enum Option<T> {{ Some(T), None }}
         fn main() -> int {{ let x = {expr}; print(2); return 0; }}"
    );
    assert_eq!(run_source(&unannotated).unwrap(), "2\n");
}

#[test]
fn mangling_collision_is_a_clear_error() {
    // Pair<int, string> mangles to Pair__int__string, which is
    // also the user's struct name: reject with a clear message
    // instead of merging the two definitions.
    let err = run_source(
        "struct Pair<T, U> { first: T, second: U }
         struct Pair__int__string { x: int }
         fn main() -> int {
             let p = Pair { first: 1, second: \"s\" };
             let q = Pair__int__string { x: 9 };
             print(p.first + q.x);
             return 0;
         }",
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("collides"), "err: {err}");

    // Without the instantiation, the name itself is fine.
    let out = run_source(
        "struct Pair__int__string { x: int }
         fn main() -> int {
             let q = Pair__int__string { x: 9 };
             print(q.x);
             return 0;
         }",
    )
    .unwrap();
    assert_eq!(out, "9\n");
}

#[test]
fn stdlib_clamp_float_and_repeat() {
    let dir = temp_test_dir("stdlib-clamp-repeat");
    std::fs::write(
        dir.join("main.uni"),
        "import \"std\";
         fn main() -> int {
             print(std::clamp_float(2.5, 0.0, 1.0));
             print(std::clamp_float(0.0 - 2.5, 0.0, 1.0));
             print(std::clamp_float(0.5, 0.0, 1.0));
             print(std::repeat(\"abc\", 5));
             print(len(std::repeat(\"ab\", 100000)));
             print(len(std::repeat(\"ab\", 0)));
             print(len(std::repeat(\"ab\", 0 - 3)));
             print(std::repeat(\"x\", 1));
             return 0;
         }",
    )
    .unwrap();
    let out = unic::run_file(&dir.join("main.uni")).unwrap();
    assert_eq!(
        out,
        "1.0\n0.0\n0.5\nabcabcabcabcabc\n200000\n0\n0\nx\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn float_formatting_is_canonical_across_targets() {
    // Canonical Uni float formatting (see `format_float` in
    // ast.rs): shortest round-trip digits, ".0" on integers,
    // scientific outside decimal exponents [-4, 15]. C %g, JS
    // String(v) and Python str(v) all disagree with this, so
    // those runtimes carry their own uni_format_float; the
    // differential script (scripts/test_backends.sh) checks the
    // generated programs print exactly this VM output.
    let source = "fn main() -> int {
             print(1.0);
             print(-0.0);
             print(0.1 + 0.2);
             print(1.0 / 3.0);
             print(1234567890123456.0);
             print(10000000000000000.0);
             print(1.5e20);
             print(0.0001);
             print(0.00001);
             print(1.0 / 0.0);
             print(-1.0 / 0.0);
             print(0.0 / 0.0);
             print(to_string(2.5e-10));
             return 0;
         }";
    let out = run_source(source).unwrap();
    assert_eq!(
        out,
        "1.0\n-0.0\n0.30000000000000004\n0.3333333333333333\n\
         1234567890123456.0\n1e16\n1.5e20\n0.0001\n1e-5\n\
         Infinity\n-Infinity\nNaN\n2.5e-10\n"
    );
    for target in [Target::JavaScript, Target::Python] {
        let generated = generate_source(source, target).unwrap();
        assert!(
            generated.contains("uni_format_float"),
            "target {} lacks the canonical float formatter",
            target.name()
        );
    }
    let c = generate_source(source, Target::C).unwrap();
    assert!(!c.contains("\"%g"), "generated C still formats floats with %g");
    let x86 = generate_source(source, Target::X86).unwrap();
    assert!(
        x86.contains("uni_rt_to_string_float"),
        "x86-64 lacks the canonical float formatter"
    );
    assert!(
        !x86.contains("\"%g"),
        "generated x86-64 still formats floats with %g"
    );
}

#[test]
fn x86_float_formatting_is_canonical() {
    // The x86-64 runtime helper must carry the canonical layout
    // (shortest round-trip via %.*e/strtod, spelled-out specials),
    // and print(float) must route through it rather than printf %g.
    // scripts/test_backends.sh runs the generated assembly and
    // diffs its float output against the VM.
    let source = "fn main() -> int {
             print(1.0);
             print(to_string(0.1 + 0.2));
             return 0;
         }";
    let x86 = generate_source(source, Target::X86).unwrap();
    for needle in [
        "uni_rt_to_string_float:",
        ".asciz \"%.*e\"",
        ".asciz \"NaN\"",
        ".asciz \"Infinity\"",
        ".asciz \"-Infinity\"",
        ".asciz \"-0.0\"",
        "call strtod@PLT",
    ] {
        assert!(x86.contains(needle), "x86-64 output lacks {needle}");
    }
    assert!(!x86.contains("\"%g"), "x86-64 still formats floats with %g");
}
