
<!-- payhip-funnel -->
> **▶ Get Linux UniC ready to use:** [Buy on Payhip — instant download](https://payhip.com/b/OZlFm?utm_source=github&utm_medium=readme&utm_campaign=UniC) · Support: amexsimoes@gmail.com
> Prefer building from source? This repo has you covered — see the install/build docs below.
<!-- /payhip-funnel -->

<p align="center"><img src="assets/banner.svg" alt="UniC — one language, seven back ends" width="100%"></p>

<p align="center">
  <a href="https://github.com/SimoesCTT/UniC/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/SimoesCTT/UniC/actions/workflows/ci.yml/badge.svg"></a>
  <img alt="Pure Rust" src="https://img.shields.io/badge/Rust-pure%20%2F%20std--only-dea584">
  <img alt="Zero external crates" src="https://img.shields.io/badge/external%20crates-zero-brightgreen">
  <img alt="Seven back ends" src="https://img.shields.io/badge/back%20ends-7-blue">
</p>

> **Write Uni once. Compile it to a VM, C, JavaScript, Python, Rust,
> WebAssembly, or x86-64 assembly — with the whole language implemented on
> every target and differential tests checking that the targets agree.**

# UniC — a universal compiler in pure Rust

UniC is a complete compiler written in **pure Rust**: only the standard
library, **zero external crates**, no FFI, no shelling out to other tools.

It is **universal** in the multi-target sense: one source language (Uni),
one complete front end, and **seven back ends**, every one of which
implements the whole language:

| Target | Output | Run it with |
| --- | --- | --- |
| `vm` | bytecode listing + built-in stack VM | `unic run program.uni` |
| `c` | C source (GNU statement expressions) | `gcc -O2 program.c -o program -lm && ./program` |
| `js` | JavaScript (ints are `BigInt`, so i64 stays exact) | `node program.js` |
| `python` | Python 3 source | `python3 program.py` |
| `rust` | Rust source | `rustc -O program.rs -o program && ./program` |
| `wasm` | WebAssembly text (`.wat`) | see "Running the WASM output" below |
| `x86` | x86-64 assembly (AT&T, System V, Linux) | `gcc program.s -o program -lm && ./program` |

To be precise about scope: no compiler literally compiles *every*
language ever written. UniC compiles the Uni language below to all of
the targets above, and its architecture (front end → checked AST →
optimizer → back ends) is the standard one used by universal/multi-target
compilers, so new front ends or back ends slot in beside the existing ones.

## Why UniC?

- **A real compiler, not a transpiler demo:** lexer, recursive-descent parser,
  type checker, optimizer, module linker, monomorphizing generics, closure
  defunctionalization, bytecode VM, and six code generators.
- **No dependency tree:** the compiler is pure Rust using only `std`. No
  external crates, no FFI, and no shelling out.
- **Whole-language back ends:** arrays, structs, enums, match, modules,
  generics, closures, input, files, and the embedded standard library work on
  all seven targets.
- **Checked for agreement:** examples are compiled and run across the VM, C,
  JavaScript, Python, Rust, and x86-64 back ends and their outputs diffed.
- **Readable output:** inspect the AST, bytecode, or generated source for any
  target.

## Quick start

```sh
git clone https://github.com/SimoesCTT/UniC.git
cd UniC
cargo build --release
./target/release/unic run examples/closures.uni
./target/release/unic build examples/generics.uni --target all --out-dir out/
```


## Commands

```
unic run <file> [-- <args>...]        Compile and run on the bytecode VM
unic check <file>                     Parse and type-check only
unic build <file> --target <target>   Generate code (vm|c|js|python|rust|wasm|x86)
unic build <file> --target all --out-dir <dir>
unic ast <file>                       Print the parsed, optimized program
unic bytecode <file>                  Print the bytecode listing
unic help
```

Options: `-o <file>` output file, `--no-opt` disable the optimizer.

## The Uni language

```uni
fn fib(n: int) -> int {
    if n < 2 {
        return n;
    }
    return fib(n - 1) + fib(n - 2);
}

fn main() -> int {
    for i in 0..15 {
        print(fib(i));
    }
    print("done: " + "fib");
    return 0;
}
```

### Types

`int` (i64), `float` (f64), `bool`, `string`, `void` (return type only),
dynamic arrays `T[]` (nestable: `int[][]`), user-defined structs,
enums with payloads, generic types (`Pair<int, string>`), and function
types (`fn(int) -> int`, parenthesize for arrays: `(fn(int) -> int)[]`).
There is no implicit numeric conversion; use the built-ins `int(x)` and
`float(x)`. `len(s)` returns the UTF-8 byte length of a string;
`len(a)` returns an array's element count.

### Arrays and structs

```uni
struct Point {
    x: int,
    y: int
}

fn main() -> int {
    let points: Point[] = [];              // empty array needs annotation
    push(points, Point { x: 3, y: 4 });     // struct literal
    push(points, Point { x: 10, y: 0 });
    points[0].x = 30;                       // index + field assignment
    for p in points {                       // for-each over a snapshot
        print(p.x + p.y);
    }
    let numbers = [1, 2, 3];                // array literal
    print(pop(numbers));                    // removes and returns last
    return 0;
}
```

Arrays and structs have **reference semantics** on every target:
assignment, argument passing and storing into another array/struct alias
the same heap object, so mutation is visible through every alias.
`let` immutability prevents rebinding a name, not mutating the object it
refers to. Indexing is bounds-checked everywhere (a runtime error, trap
or panic — never silent garbage), and `pop` on an empty array is a
runtime error. `for x in array` iterates a shallow snapshot taken at
loop entry, so `push` inside the body does not extend the iteration.
Struct names must start with an uppercase letter; struct types may be
recursive through arrays (`struct Tree { children: Tree[] }`). Arrays
and structs cannot be printed or compared with `==` directly — print or
compare their elements/fields. See `examples/arrays.uni` and
`examples/structs.uni`.

### Enums and match

```uni
enum Shape {
    Circle(int),
    Rect(int, int),
    Unit
}

fn area(shape: Shape) -> int {
    return match shape {              // match as an expression
        Shape::Circle(r) => 3 * r * r,
        Shape::Rect(w, h) => w * h,
        Shape::Unit => 1
    };
}

fn describe(shape: Shape) {
    match shape {                     // match as a statement
        Shape::Circle(r) => { print(r); }
        _ => { print("not a circle"); }
    }
}
```

Variants may carry payloads of any type, including the enum itself
(`enum List { Nil, Cons(int, List) }`), arrays and structs. Match is
**exhaustive**: every variant must be covered or a `_` wildcard arm
added, and duplicate or unreachable arms are compile errors. Pattern
bindings are immutable; `_` as a binding ignores that payload. All arms
of a match expression must have the same type. Enum and variant names
must start with an uppercase letter. Like arrays and structs, enums are
heap values with reference semantics and cannot be printed or compared
with `==` directly. See `examples/enums.uni`.

### Modules and imports

A program can span multiple files. `import "path.uni";` loads another
file (path relative to the importing file); its module name is the file
stem. Items are private unless declared `pub`, and are referenced with
qualified names:

```uni
// math.uni
fn multiply(a: int, b: int) -> int { return a * b; }   // private
pub fn square(n: int) -> int { return multiply(n, n); }
```

```uni
// main.uni
import "math.uni";
import "geometry.uni";   // geometry also imports math: loaded once

fn main() -> int {
    print(math::square(3));
    let point = geometry::Point { x: 3, y: 4 };
    let shape: geometry::Shape = geometry::Shape::Circle(2);
    return 0;
}
```

Imports are transitive (a module can import modules that import other
modules), diamond imports load a module once, and import cycles are a
compile error. A module may only use qualified names from modules it
directly imports, and only their `pub` items — qualified functions
(`math::square(...)`), struct literals (`geometry::Point { ... }`),
enum variants (`geometry::Shape::Circle(2)`), type annotations
(`geometry::Shape`) and match patterns
(`geometry::Shape::Circle(r) => ...`) are all supported. The entry
file must define `main`. Module names must start with a lowercase
letter. See `examples/modules.uni` with `examples/modules/`.

### Generics

Functions, structs and enums may take type parameters. Type arguments
are usually inferred from arguments, field/payload values, or the
expected type; write them explicitly when inference cannot
(`id::<int>(x)`, `Pair<int, string> { ... }`, `Option<int>::None`):

```uni
struct Pair<T, U> { first: T, second: U }
enum Option<T> { Some(T), None }

fn swap<T, U>(p: Pair<T, U>) -> Pair<U, T> {
    return Pair { first: p.second, second: p.first };
}

fn unwrap_or<T>(opt: Option<T>, fallback: T) -> T {
    return match opt {
        Option::Some(v) => v,
        Option::None => fallback
    };
}
```

Generics are monomorphized: each concrete use instantiates a
specialized copy, so there is no runtime cost and every back end gets
them identically. Unused generic definitions are not instantiated,
but they are still validated for errors that do not depend on the
type arguments (unknown types, variables and functions, wrong
argument counts, bad struct/enum literals and patterns, duplicate
fields/variants/parameters); errors that depend on the concrete
type arguments are reported when the definition is instantiated.
See `examples/generics.uni`.

### Closures

`fn(params) -> type { body }` is a closure literal; `=> expr` is
shorthand for a single-expression body. Closures capture variables
from their surroundings by value (arrays/structs/enums still alias,
per reference semantics), and captured variables persist across calls,
so a closure can hold state. Named functions can be used as values
wherever a function type is expected:

```uni
fn apply(f: fn(int) -> int, x: int) -> int { return f(x); }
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
    print(inc());   // 1
    print(inc());   // 2
    return 0;
}
```

Closures can be stored in variables, arrays and struct fields, passed
and returned. They are lowered by defunctionalization (each function
type becomes a generated enum of its lambda sites plus a dispatch
function), so they work identically on every target, including WASM
and x86-64. See `examples/closures.uni`.

### Standard library and input

`import "std";` loads the standard library (written in Uni itself, no
file needed): `std::Option<T>` / `std::Result<T, E>`, string helpers
(`upper`, `lower`, `trim`, `split`, `join`, `contains`, `index_of`,
`starts_with`, `ends_with`, `repeat`, `reverse`), numeric helpers
(`abs_int`, `min_int`, `max_int`, `clamp_int`, and the float variants
`abs_float`, `min_float`, `max_float`, `clamp_float`),
`parse_int_or`, and array helpers `map` / `filter` / `fold` (generic,
taking closures), `sum_ints`, `contains_int`, `sort_ints`.
String helpers are byte-oriented (ASCII), matching `len(string)`
being the UTF-8 byte length; non-ASCII text passes through
`upper`/`lower`/`reverse` byte-wise in a consistent (if not
Unicode-aware) way on every target. See `examples/stdlib.uni`.

Primitive builtins available without importing anything:

| Builtin | Meaning |
| --- | --- |
| `args() -> string[]` | program arguments (excluding program name) |
| `read_line() -> string` | one stdin line, newline stripped, `""` at EOF |
| `read_file(path) -> string` | whole file; runtime error if unreadable |
| `write_file(path, contents)` | write whole file |
| `exit(code)` | exit the process with `code` (wraps modulo 256, like an OS exit status) |
| `parse_int(s) -> int` | trimmed parse; invalid input gives 0 |
| `parse_float(s) -> float` | trimmed parse; invalid input gives NaN |
| `to_string(x) -> string` | int / float / bool / string to string |
| `substr(s, start, len)` | byte substring, indices clamped; splitting a UTF-8 sequence yields U+FFFD replacement characters |
| `char_at(s, i)` / `char_code(s, i)` | byte at `i` as a one-character (Latin-1) string / code (`""` / -1 out of range) |
| `from_char_code(n) -> string` | Unicode scalar to string (`""` if invalid) |
| `sqrt(x)`, `pow(x, y)`, `floor(x)`, `ceil(x)` | float math |

With the VM, program arguments follow `--`:
`unic run program.uni -- hello world`. Generated programs take their
arguments normally (`./program hello`, `node program.js hello`, ...).
On WASM these are host imports (see below), imported only when used.
Invalid UTF-8 in arguments, stdin or files is replaced with U+FFFD
(lossy decoding) rather than crashing. Builtin names are reserved:
defining your own function named e.g. `len` or `exit` is a compile
error.

### Grammar

```
program    := (import | ["pub"] (function | struct | enum))*
import     := "import" string ";"
struct     := "struct" Ident ["<" Ident ("," Ident)* ">"] "{" field ("," field)* "}"
enum       := "enum" Ident ["<" Ident ("," Ident)* ">"] "{" variant ("," variant)* "}"
variant    := Ident ["(" type ("," type)* ")"]
field      := ident ":" type
function   := "fn" ident ["<" Ident ("," Ident)* ">"]
              "(" [param ("," param)*] ")" ["->" type] block
type       := "int" | "float" | "bool" | "string" | "void" | Ident
              | [ident "::"] Ident ["<" type ("," type)* ">"]
              | "fn" "(" [type ("," type)*] ")" ["->" type]
              | "(" type ")" | type "[]"
param      := ident ":" type
block      := "{" statement* "}"
statement  := "let" ["mut"] ident [":" type] "=" expr ";"
            | place "=" expr ";"        (place: ident, expr[expr], expr.ident)
            | "print" "(" expr ")" ";"
            | "return" [expr] ";"
            | "if" expr block ["else" (block | if-statement)]
            | "while" expr block
            | "for" ident "in" expr ".." expr block
            | "for" ident "in" expr block   (for-each over an array)
            | "match" expr "{" (pattern "=>" block)* "}"
            | "break" ";" | "continue" ";"
            | block
            | expr ";"
expr       := or
or         := and ("||" and)*
and        := equality ("&&" equality)*
equality   := comparison (("==" | "!=") comparison)*
comparison := term (("<" | "<=" | ">" | ">=") term)*
term       := factor (("+" | "-") factor)*
factor     := unary (("*" | "/" | "%") unary)*
unary      := ("-" | "!") unary | primary
primary    := int | float | string | "true" | "false"
            | ident | ident "(" [expr ("," expr)*] ")" | "(" expr ")"
            | "[" [expr ("," expr)*] "]"              (array literal)
            | Ident "{" ident ":" expr ("," ident ":" expr)* "}"
            | Ident "::" Ident ["(" [expr ("," expr)*] ")"]
            | "match" expr "{" pattern "=>" expr ("," pattern "=>" expr)* "}"
            | "fn" "(" [param ("," param)*] ")" ["->" type] (block | "=>" expr)
pattern    := "_" | [ident "::"] Ident "::" Ident ["(" [ident ("," ident)*] ")"]
postfix    := primary ("[" expr "]" | "." ident | "(" [expr ("," expr)*] ")")*
```

### Semantics

- `fn main() -> int` or `fn main()` is the entry point; an `int` return
  value becomes the process exit code (wrapping modulo 256).
  A runtime error (division by zero, out-of-bounds index, unreadable
  file, ...) prints one `runtime error: ...` line to stderr and exits
  with code 1 on every target; output printed before the error is
  preserved.
- Variables are immutable unless declared `let mut`. Parameters and
  `for` loop variables are immutable. Inner scopes may shadow outer names.
- `for i in a..b` evaluates `a` and `b` once and iterates `a, a+1, …, b-1`
  (empty if `a >= b`). `continue` still increments.
- `&&` and `||` short-circuit on every target.
- Evaluation is left-to-right on every target: call arguments, binary
  operands, array elements, struct/enum constructor values and
  assignment parts with side effects run in source order. (C itself
  leaves argument/operand order unspecified, so the C back end
  sequences multi-part expressions through temporaries to match.)
- Integer division truncates toward zero; `%` takes the sign of the
  dividend (C/Rust semantics) on every target, including Python.
  Integer overflow wraps (two's complement) on every target — add,
  subtract, multiply, negate, and even `INT64_MIN / -1`, which yields
  `INT64_MIN` instead of trapping. Division/modulo by zero is a
  runtime error on every target (a trap on WASM).
- Float division by zero follows IEEE 754 on every target:
  `1.0 / 0.0` is infinity, `0.0 / 0.0` is NaN, and every comparison
  with NaN is false except `!=`. `int(x)` truncates toward zero and
  saturates: NaN becomes 0, too-large becomes `INT64_MAX`, too-small
  becomes `INT64_MIN`. See `examples/semantics.uni`.
- Strings support `+` (concatenation), `==`, `!=`, `len()` and `print`.
- Comments are `// line` and `/* block */`.
- The type checker rejects: undefined names, wrong argument counts/types,
  assigning to immutable variables, non-bool conditions, `break`/`continue`
  outside loops, duplicate functions/parameters/variables in a scope, and
  non-void functions that may finish without returning.

## Architecture

```
source
  -> lexer.rs       tokens with line/column, comments, string escapes
  -> parser.rs      recursive-descent parser, precedence climbing by level
  -> ast.rs         typed AST
  -> modules.rs     import loading, visibility, name mangling; the
                    standard library (stdlib.rs, written in Uni)
                    loads as `import "std";`
  -> transform.rs   monomorphization of generics and
                    defunctionalization of closures, lowering both
                    to the core language before checking
  -> checker.rs     scopes, mutability, type inference/rules (one place,
                    reused by every back end for expression types)
  -> optimizer.rs   constant folding, algebraic identities (pure operands
                    only), boolean simplification, dead branch/loop and
                    dead-after-return elimination; never folds x/0
  -> bytecode.rs    stack bytecode compiler + VM (call-depth and step
                    limits, runtime errors instead of crashes)
  -> codegen_c.rs / codegen_js.rs / codegen_python.rs / codegen_rust.rs
                    source-to-source back ends; every variable is renamed
                    uniquely, so shadowing works even in Python
  -> codegen_wasm.rs  WAT; strings are length-prefixed buffers in linear
                    memory with a bump allocator and concat/equality helpers
  -> codegen_x86.rs   x86-64; every value in a 64-bit slot (floats as bit
                    patterns), stack-passed arguments of any arity,
                    System V alignment maintained for libc calls
```

## Running the WASM output

The `.wat` module imports four print functions from `env` and exports
`memory` and `main`. Programs that use input builtins additionally
import only the host functions they need: `args_count` / `arg_len` /
`arg_copy`, `read_line_len` / `read_line_copy`, `read_file_len` /
`read_file_copy`, `write_file`, and `exit` (pointers are raw byte
pointers into linear memory; the `*_len` calls cache the value for the
matching `*_copy`). Assemble it with `wat2wasm` (from WABT) and host it
from JavaScript, for example in Node:

```js
const fs = require("fs");
let memory;
const env = {
  print_i64: (v) => console.log(v.toString()),
  print_f64: (v) => console.log(v),
  print_bool: (v) => console.log(v ? "true" : "false"),
  print_str: (ptr) => {
    const view = new DataView(memory.buffer);
    const len = view.getUint32(ptr, true);
    const bytes = new Uint8Array(memory.buffer, ptr + 4, len);
    console.log(new TextDecoder().decode(bytes));
  },
};
WebAssembly.instantiate(fs.readFileSync("program.wasm"), { env }).then(({ instance }) => {
  memory = instance.exports.memory;
  process.exitCode = Number(instance.exports.main());
});
```

## Tests

```sh
cargo test                    # unit + integration tests
./scripts/test_backends.sh    # every example x every target, outputs diffed
```

The backend script compiles the generated C, JavaScript, Python, Rust and
x86-64 and checks they print exactly what the VM prints. Float formatting
is canonical — shortest round-trip digits, `1.0` not `1`, `1e16` not
`10000000000000000`, `Infinity`/`NaN` spelled out — and identical on the
VM, C, JavaScript, Python, Rust and x86-64 targets, so the floats
example is diffed on every compiled target like the rest.

## Limitations (honest list)

- One source language (Uni), not every language. No classes or
  inheritance; structs, enums, generics, closures and modules cover
  the usual structuring needs. Unused generic definitions are not
  instantiated, so errors inside them that depend on the concrete
  type arguments are only reported once used (errors that do not
  depend on the type arguments are always reported).
- WASM `to_string(float)` formatting is approximate (fixed notation
  with up to 10 fractional digits in the common range) and WASM
  `pow` for non-integer exponents is an approximation; integer
  exponents are exact. Every other target uses the canonical
  formatting described under Tests.
- The x86-64 back end targets Linux/System V and links against libc.
- Generated C uses GNU statement expressions for match expressions, so
  it needs GCC or Clang rather than a strict C11-only compiler.
- Generated C, WASM and x86-64 do not free heap objects (strings,
  arrays, structs) — fine for short-lived programs; a real runtime
  would use an arena or GC.
- The VM caps call depth at 10,000 and total steps at 10^9 to turn
  infinite recursion/loops into errors instead of hangs.
- Strings containing NUL bytes (`"a\0b"`, `from_char_code(0)`) work
  on the VM, JavaScript, Python, Rust and WASM targets, but the C and
  x86-64 back ends use C strings, so there a string ends at its first
  NUL byte.
- A user definition whose name collides with a generic
  instantiation's mangled name (e.g. a struct literally named
  `Pair__int__string` alongside `Pair<int, string>`) is rejected with
  a clear error; rename the user definition.

## Licence

UniC is **source-available**, not open source. It is distributed under the
custom UniC Source-Available Licence 1.0 in `LICENSE`. In short: individuals
may use, modify, and redistribute UniC, including building and using it on
Linux, but Linux distributions may not package or redistribute UniC or
derivative works without prior written permission. Programs written in Uni
and output generated by UniC are not restricted by the licence.


## More from SimoesCTT

- **[ferrilint](https://github.com/SimoesCTT/ferrilint)** — pure-Rust RPM,
  spec-file, CPIO, and ELF security auditing with JSON/SARIF reporting.
- **[ferrifirm](https://github.com/SimoesCTT/ferrifirm)** — experimental
  bare-metal x86-64 firmware in Rust.

## Install

### Build from source

```sh
git clone https://github.com/SimoesCTT/UniC.git
cd UniC
cargo build --release --locked
./target/release/unic --help
```

### Packages

Author-published Linux packages (dnf/zypper repository) are being set up at
<https://github.com/SimoesCTT/packages>. These are published by the author
directly; Linux distributions (including Fedora/Copr and openSUSE) may not
package or redistribute this software without prior written permission, per
the licence in `LICENSE` (see `LICENSING.md` where present). Individual use
is permitted under that licence.
