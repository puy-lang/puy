#!/bin/sh
# Installs Puy (puy, puy-runtime and puy-stub) from GitHub Releases on Linux and macOS:
#
#     curl -fsSL https://github.com/puy-lang/puy/releases/latest/download/install.sh | sh
#
# Environment variables:
#   PUY_VERSION           the version to install (`0.1.0` or `v0.1.0`); the latest by default
#   PUY_INSTALL_DIR       where to put the executables; `$PUY_HOME/bin` by default
#   PUY_HOME              the home of Puy; `~/.puy` by default
#   PUY_TOOLCHAIN_MIRROR  where to download from instead of GitHub Releases: a URL or a local
#                         directory laid out as the releases are
#                         (`<mirror>/download/v<version>/<file>` and
#                         `<mirror>/latest/download/<file>`)
#
# The archive is checked against the SHA-256 in `SHA256SUMS` before anything is installed.
# Running the script again replaces the installed version. It does not edit shell profiles: when
# the directory is not on PATH, it prints the line to add.

set -eu

RELEASES="https://github.com/puy-lang/puy/releases"

say() {
    printf 'puy-install: %s\n' "$1"
}

fail() {
    printf 'puy-install: error: %s\n' "$1" >&2
    exit 1
}

# The name of the release target for this computer
detect_target() {
    os=$(uname -s)
    arch=$(uname -m)
    if [ "$os" = Darwin ] && [ "$arch" = x86_64 ]; then
        # A shell under Rosetta reports x86_64 on an Apple silicon Mac
        if [ "$(sysctl -n hw.optional.arm64 2>/dev/null || true)" = 1 ]; then
            arch=arm64
        fi
    fi
    case "$os/$arch" in
        Linux/x86_64 | Linux/amd64) echo linux-x64 ;;
        Linux/aarch64 | Linux/arm64) echo linux-arm64 ;;
        Darwin/x86_64) echo macos-x64 ;;
        Darwin/arm64 | Darwin/aarch64) echo macos-arm64 ;;
        *) fail "no release of Puy for $os on $arch (Windows: use install.ps1)" ;;
    esac
}

# fetch <URL or path> <file>: downloads (or copies, from a local mirror) to <file>
fetch() {
    case "$1" in
        http://* | https://*)
            if command -v curl >/dev/null 2>&1; then
                curl -fsSL --retry 3 -o "$2" "$1" || fail "cannot download $1"
            elif command -v wget >/dev/null 2>&1; then
                wget -q -O "$2" "$1" || fail "cannot download $1"
            else
                fail "neither curl nor wget is available"
            fi
            ;;
        file://*)
            cp "${1#file://}" "$2" 2>/dev/null || fail "cannot read ${1#file://}"
            ;;
        *)
            cp "$1" "$2" 2>/dev/null || fail "cannot read $1"
            ;;
    esac
}

# sha256 <file>: the SHA-256 of <file> in lowercase hexadecimal
sha256() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d ' ' -f 1
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | cut -d ' ' -f 1
    else
        fail "neither sha256sum nor shasum is available to check the download"
    fi
}

main() {
    target=$(detect_target)
    base=${PUY_TOOLCHAIN_MIRROR:-$RELEASES}
    base=${base%/}
    if [ -n "${PUY_VERSION:-}" ]; then
        dir="download/v${PUY_VERSION#v}"
    else
        dir="latest/download"
    fi
    home=${PUY_HOME:-$HOME/.puy}
    bin=${PUY_INSTALL_DIR:-$home/bin}

    tmp=$(mktemp -d 2>/dev/null || mktemp -d -t puy-install)
    trap 'rm -rf "$tmp"' EXIT
    trap 'exit 1' INT TERM

    fetch "$base/$dir/SHA256SUMS" "$tmp/SHA256SUMS"
    # A line is `<SHA-256>  puy-<version>-<target>.tar.gz` (the version starts with a digit:
    # not `puy-runtime-<version>-<target>.tar.gz`, the archive of the runtime alone)
    line=$(grep -E "^[0-9a-f]{64}  puy-[0-9][^ ]*-$target\.tar\.gz\$" "$tmp/SHA256SUMS" | head -n 1 || true)
    [ -n "$line" ] || fail "the release has no archive for $target"
    want=${line%% *}
    archive=${line##* }
    version=${archive#puy-}
    version=${version%-"$target".tar.gz}

    say "downloading Puy $version for $target"
    fetch "$base/$dir/$archive" "$tmp/$archive"
    got=$(sha256 "$tmp/$archive")
    [ "$got" = "$want" ] || fail "the SHA-256 of $archive is $got, and SHA256SUMS says $want"

    mkdir "$tmp/unpacked"
    tar -xzf "$tmp/$archive" -C "$tmp/unpacked" || fail "cannot unpack $archive"
    from="$tmp/unpacked/puy-$version-$target"
    # The version this run replaces: `puy 0.3.0 (...)`; empty when there is none, or it does not run
    old=$(PUY_TOOLCHAIN=local "$bin/puy" --version 2>/dev/null | sed -n 's/^puy \([^ ]*\).*/\1/p' || true)
    mkdir -p "$bin" || fail "cannot create $bin"
    for exe in puy puy-runtime puy-stub; do
        [ -f "$from/$exe" ] || fail "$archive has no $exe"
        # Copy next to the old file, then rename over it: a running puy keeps its file
        cp "$from/$exe" "$bin/.$exe.new" || fail "cannot write to $bin"
        chmod 755 "$bin/.$exe.new"
        mv -f "$bin/.$exe.new" "$bin/$exe" || fail "cannot write to $bin"
    done
    say "installed puy, puy-runtime and puy-stub $version in $bin"
    # Only a version that switches (0.4.0 or later) knows `+local`
    if [ -n "$old" ] && [ "$old" != "$version" ] && "$bin/puy" +local --version >/dev/null 2>&1; then
        say "replaced $old; a project with a puy.lock still runs the version written there"
        say "to move a project to the latest version, run \`puy +latest lock\` in it"
    fi

    case ":${PATH:-}:" in
        *":$bin:"*) ;;
        *)
            say "$bin is not on PATH; add it in your shell's profile:"
            # The line is shown as written, with `$PATH` for the shell to expand
            # shellcheck disable=SC2016
            printf '\n    export PATH="%s:$PATH"\n\n' "$bin"
            ;;
    esac
}

main "$@"
