#!/bin/sh
# Run a command (cargo) in a container with glibc 2.28, the oldest one the runtime for glibc and
# its `puy` run with (docs/spec/build.md 8.1): what is linked there takes no newer symbols.
#
# Usage: .github/scripts/old-glibc.sh cargo build --release --locked --target x86_64-unknown-linux-gnu ...
#
# The container is manylinux_2_28 of the Python Packaging Authority, which wheels are built in. It
# has a C compiler; Rust and the crates (`cargo fetch` first) are those of this computer. Requires
# Docker.
set -eu

cargo_home="${CARGO_HOME:-$HOME/.cargo}"
rustup_home="${RUSTUP_HOME:-$HOME/.rustup}"
exec docker run --rm --network none --user "$(id -u):$(id -g)" \
  -v "$PWD:$PWD" -v "$cargo_home:$cargo_home" -v "$rustup_home:$rustup_home" -w "$PWD" \
  -e HOME=/tmp -e CARGO_HOME="$cargo_home" -e RUSTUP_HOME="$rustup_home" \
  -e PATH="$cargo_home/bin:/opt/rh/gcc-toolset-14/root/usr/bin:/usr/local/bin:/usr/bin:/bin" \
  -e PUY_PUBLISHED_BUILD="${PUY_PUBLISHED_BUILD:-}" -e CARGO_NET_OFFLINE=true \
  "quay.io/pypa/manylinux_2_28_$(uname -m)" "$@"
