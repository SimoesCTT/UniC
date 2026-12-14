# Changelog

## 3.0.1

- Differential-testing bugfix release across all seven back ends.
- Preserved stdout before runtime errors and normalized clean one-line
  runtime errors with exit code 1.
- Fixed exit-code wrapping, x86-64 division-by-zero handling, non-ASCII
  string behaviour, Python file-input handling, and generated Rust/JavaScript/
  Python error reporting.
- Hardened the checker against extra type arguments, duplicate type
  parameters, immutable-capture assignment, and builtin redefinition.
- Bounded generic instantiation to prevent compiler memory exhaustion.
- Added `std::clamp_float` and improved `std::repeat`.

## 3.0.0

- Added generics with inference and monomorphization.
- Added closures, function types, captured state, and defunctionalization.
- Added the embedded `std` module.
- Added command-line arguments, stdin, file I/O, parsing, string, and math
  builtins across VM, C, JavaScript, Python, Rust, WebAssembly, and x86-64.

## 2.2.1

- Unified wrapping integer arithmetic, IEEE float division, saturating
  `int(float)`, and NaN comparison semantics across targets.

## 2.2.0

- Added modules, imports, qualified names, `pub` visibility, transitive and
  diamond imports, and cycle detection.

## 2.1.0

- Added enums with payloads and exhaustive `match` expressions/statements.

## 2.0.0

- Added dynamic arrays, structs, for-each loops, reference semantics, and
  bounds checking on every target.

## 1.0.0

- Initial lexer, parser, type checker, optimizer, bytecode VM, and C,
  JavaScript, Python, Rust, WebAssembly, and x86-64 back ends.
