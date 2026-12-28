#!/bin/sh
# Run a command (cargo) with the environment that links the musl target of this computer
# dynamically, for the runtime that loads the shared libraries of prebuilt extensions and for the
# libraries themselves (docs/spec/build.md 6.11, 8.1).
#
# Usage: .github/scripts/musl-dynamic.sh cargo build --release --target x86_64-unknown-linux-musl ...
#
# Rust links the dynamic executables and libraries of musl with `libgcc_s`, which few systems have
# for musl. A `libgcc_s.so` that is only a linker script puts the unwinder Rust comes with into
# them instead, so that they need nothing but the libc. Requires `musl-gcc` (the package
# `musl-tools` of Debian and Ubuntu) and the target added with rustup.
set -eu

target="$(uname -m)-unknown-linux-musl"
key=$(echo "$target" | tr a-z- A-Z_)
dir="$PWD/target/musl-dynamic-link"
mkdir -p "$dir"
cp "$(rustc --print sysroot)/lib/rustlib/$target/lib/self-contained/libunwind.a" "$dir/"
echo 'INPUT(-lunwind)' > "$dir/libgcc_s.so"

export "CC_$(echo "$target" | tr - _)=musl-gcc"
export "CARGO_TARGET_${key}_LINKER=musl-gcc"
export "CARGO_TARGET_${key}_RUSTFLAGS=-C target-feature=-crt-static -L native=$dir"
exec "$@"
