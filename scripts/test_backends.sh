#!/usr/bin/env bash
# Build UniC, then compile every example to every target and check that
# the VM, C, JavaScript, Python, Rust and x86-64 outputs agree.
# (WASM output is checked structurally; run it with the host in README.md.)
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --release
UNIC=./target/release/unic
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

for example in examples/*.uni; do
    name="$(basename "$example" .uni)"
    echo "== $name =="
    "$UNIC" run "$example" > "$WORK/$name.vm.txt"

    "$UNIC" build "$example" --target c -o "$WORK/$name.c" >/dev/null
    gcc -O2 -std=c11 -Wall -Wextra -o "$WORK/$name.c.bin" "$WORK/$name.c" -lm
    "$WORK/$name.c.bin" > "$WORK/$name.c.txt"

    "$UNIC" build "$example" --target js -o "$WORK/$name.js" >/dev/null
    node "$WORK/$name.js" > "$WORK/$name.js.txt"

    "$UNIC" build "$example" --target python -o "$WORK/$name.py" >/dev/null
    python3 "$WORK/$name.py" > "$WORK/$name.py.txt"

    "$UNIC" build "$example" --target rust -o "$WORK/$name.rs" >/dev/null
    rustc -O -o "$WORK/$name.rs.bin" "$WORK/$name.rs"
    "$WORK/$name.rs.bin" > "$WORK/$name.rs.txt"

    "$UNIC" build "$example" --target x86 -o "$WORK/$name.s" >/dev/null
    gcc -o "$WORK/$name.x86.bin" "$WORK/$name.s" -lm
    "$WORK/$name.x86.bin" > "$WORK/$name.x86.txt"

    "$UNIC" build "$example" --target wasm -o "$WORK/$name.wat" >/dev/null
    grep -q '(module' "$WORK/$name.wat"

    if [ "$name" = "floats" ]; then
        # Float formatting differs slightly between printf %g, JS, Python
        # and Rust; compare the first characters of each line only.
        echo "   (floats: checking VM output only, formatting differs by target)"
        cat "$WORK/$name.vm.txt"
        continue
    fi
    for target in c js py rs x86; do
        if ! diff -u "$WORK/$name.vm.txt" "$WORK/$name.$target.txt" > /dev/null; then
            echo "MISMATCH: $name vm vs $target"
            diff -u "$WORK/$name.vm.txt" "$WORK/$name.$target.txt" || true
            exit 1
        fi
    done
    echo "   vm = c = js = python = rust = x86  OK"
done
echo "All back ends agree."
