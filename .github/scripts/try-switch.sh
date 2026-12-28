#!/usr/bin/env bash
# Check that a `puy` of a release hands a project over to another released version, and that the
# project moves to the new version only when asked (docs/spec/build.md 8.8).
#
# Usage: .github/scripts/try-switch.sh <puy> <other version> <mirror>
#
# The other version is fetched from GitHub Releases, as a user's `puy` does. <mirror> has the
# archives of <puy> under `download/v<version>/`; it stands in for the release that is not
# published yet, so that `+latest` finds it. Runs in Git's bash on Windows too.
set -euo pipefail

puy=$1
other=$2
mirror=$3

work=$(mktemp -d)
trap 'rm -rf "$work" || true' EXIT
mkdir -p "$work/app"

# native <path>: the path in the form <puy> reads
native() {
  if command -v cygpath >/dev/null 2>&1; then cygpath -w "$1"; else printf '%s\n' "$1"; fi
}

# expect <what> <wanted> <got>
expect() {
  if [ "$2" != "$3" ]; then
    echo "$1: expected \`$2\`, got \`$3\`" >&2
    exit 1
  fi
  echo "$1: $3"
}

# What the environment of the runner may set would decide the version
unset PUY_TOOLCHAIN PUY_TOOLCHAIN_FETCH PUY_TOOLCHAIN_MIRROR PUY_OFFLINE
PUY_HOME=$(native "$work/home")
export PUY_HOME

version=$("$puy" +local --version | sed -n 's/^puy \([^ ]*\).*/\1/p')
if [ "$version" = "$other" ]; then
  echo "\`$puy\` is $other itself: there is nothing to switch to" >&2
  exit 1
fi

mkdir -p "$mirror/latest/download"
cp "$mirror/download/v$version/"* "$mirror/latest/download/"

cd "$work/app"
printf '[package]\nname = "app"\nedition = "2027"\n' > puy.toml
echo 'uses Puy.Runtime; WriteLn(TRuntime.Version);' > main.pas

# A project locked by the other version
printf 'version = 1\ntoolchain = "%s"\n' "$other" > puy.lock

# Without fetching, the version that is not here is an error, not another version
if PUY_TOOLCHAIN_FETCH=0 "$puy" run main.pas > stopped.txt 2>&1; then
  echo "\`PUY_TOOLCHAIN_FETCH=0\` ran the program:" >&2
  cat stopped.txt >&2
  exit 1
fi
grep -F "puy \`$other\` is not installed" stopped.txt

# It is fetched on the first run (once more after a failure of the network), and is there on the
# second
fetched=$("$puy" run main.pas) || { sleep 15; fetched=$("$puy" run main.pas); }
expect "locked" "$other" "$fetched"
expect "locked, offline" "$other" "$(PUY_OFFLINE=1 "$puy" run main.pas)"
expect "+local" "$version" "$("$puy" +local run main.pas)"
expect "PUY_TOOLCHAIN=local" "$version" "$(PUY_TOOLCHAIN=local "$puy" run main.pas)"

# The other version writes the lock file itself, and `+latest` moves the project
"$puy" lock
grep -Fx "toolchain = \"$other\"" puy.lock
PUY_TOOLCHAIN_MIRROR=$(native "$mirror") "$puy" +latest lock
grep -Fx "toolchain = \"$version\"" puy.lock
expect "moved" "$version" "$("$puy" run main.pas)"
