# Contributing to UniC

Bug reports with a minimal `.uni` reproduction are especially valuable.

UniC has three hard project constraints:

1. The compiler is pure Rust and uses only the standard library.
2. It has zero external crates, no FFI, and does not shell out.
3. Every language feature must work on all seven back ends, or the exception
   must be explicitly documented and tested.

Before submitting a change, run:

```sh
cargo test --locked
./scripts/test_backends.sh
```

For a cross-target bug, include the Uni program, the command used, the output
from each affected target, and the expected output.
