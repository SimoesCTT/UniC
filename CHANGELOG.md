# Changelog

## 3.0.5

- Unused generic templates are now validated: a generic function,
  struct or enum that is never instantiated is still checked for
  errors that do not depend on its type arguments — unknown type
  names, wrong numbers of type arguments, duplicate
  fields/variants/parameters, `void` fields and payloads, undefined
  variables, assignment targets and functions, wrong argument
  counts (including builtins), struct literals with
  unknown/missing/duplicate fields, enum literals and match
  patterns naming unknown enums/variants or the wrong number of
  payload values/bindings, and `break`/`continue` outside a loop.
  Previously such a template was dropped by monomorphization before
  the checker ran, so those errors were silently accepted until the
  template happened to be used. Errors that depend on the concrete
  type arguments are still reported at instantiation time, and a
  template valid for some type arguments is not rejected for
  failing at others.

## 3.0.4

- Left-to-right evaluation on the C target: C leaves function-argument
  and operand evaluation order unspecified, so generated C now
  sequences call arguments, binary operands (except short-circuit
  `&&`/`||`), array elements, struct/enum constructor values,
  index/field assignment parts and multi-argument builtins through
  temporaries in source order, matching the VM and every other
  target. Struct literal fields evaluate in source order even when
  written out of definition order, and `for` bounds evaluate
  start-then-end. The semantics example now prints side-effect
  ordering traces, diffed on every compiled target by the backend
  script.

## 3.0.3

- Canonical float formatting on x86-64: `print` and `to_string(float)`
  in generated assembly now match the VM exactly (shortest round-trip
  digits, `1.0`, `1e16`, `1e-5`, `Infinity`, `NaN`) instead of printf
  `%g` (`1`, `0.3`, `inf`). The runtime helper finds the shortest
  round-trip digits with `%.*e`/`strtod`, mirroring the C target, and
  lays them out by hand. WASM remains approximate. The differential
  backend script now diffs the floats example on x86-64 too, so every
  example is checked on every compiled target.

## 3.0.2

- Canonical float formatting: `print` and `to_string(float)` now produce
  identical output on the VM, C, JavaScript, Python and Rust targets
  (shortest round-trip digits, `1.0`, `1e16`, `1e-5`, `Infinity`, `NaN`).
  Previously C used `%g`, JavaScript `String(v)`, Python `str(v)` and
  generated Rust `Display`, so the same program printed different float
  text per target. x86-64 (`%g`) and WASM (approximate) remain as
  documented limitations. The differential backend script now checks the
  floats example exactly on C/JS/Python/Rust instead of exempting it.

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
