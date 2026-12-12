#!/usr/bin/env python3
"""Write the notices of the third-party crates linked into the release executables.

Usage: python3 .github/scripts/third-party-notices.py RUST_TARGET > THIRD-PARTY-NOTICES

Lists every crate that `puy`, `puy-runtime` and `puy-stub` link for RUST_TARGET (the normal
dependencies, without build scripts' and procedural macros', which do not end up in the
executables), with its license expression and the license and notice files the crate ships.
A text already given for an earlier crate is referred to instead of repeated. The crates of
this repository are under the LICENSE next to this file in the archive.

Requires Python 3.9 or later and Cargo, and reads the crates Cargo has downloaded (it runs
`cargo metadata`, which downloads them when needed).
"""

import json
import subprocess
import sys
from pathlib import Path

ROOTS = ["puy", "puy-runtime", "puy-stub"]
# The files a crate ships its license and notices in (compared case-insensitively)
PREFIXES = ("license", "licence", "copying", "notice", "copyright", "unlicense")


def license_files(package: dict) -> list[Path]:
    root = Path(package["manifest_path"]).parent
    found = {p for p in root.iterdir()
             if p.is_file() and p.name.lower().startswith(PREFIXES)}
    if package.get("license_file"):
        named = root / package["license_file"]
        if named.is_file():
            found.add(named)
    return sorted(found, key=lambda p: p.name.lower())


def main() -> int:
    if len(sys.argv) != 2:
        print(__doc__.strip().splitlines()[2], file=sys.stderr)
        return 2
    target = sys.argv[1]
    metadata = json.loads(subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked",
         "--filter-platform", target],
        check=True, capture_output=True, text=True,
    ).stdout)
    packages = {p["id"]: p for p in metadata["packages"]}
    members = set(metadata["workspace_members"])
    nodes = {n["id"]: n for n in metadata["resolve"]["nodes"]}
    by_name = {packages[m]["name"]: m for m in members}

    def is_proc_macro(pid: str) -> bool:
        return any("proc-macro" in t["kind"] for t in packages[pid]["targets"])

    # The normal dependencies reachable from the roots
    linked: set[str] = set()
    todo = [by_name[name] for name in ROOTS]
    seen = set(todo)
    while todo:
        pid = todo.pop()
        if pid not in members:
            linked.add(pid)
        for dep in nodes[pid]["deps"]:
            normal = any(k["kind"] is None for k in dep["dep_kinds"])
            if normal and dep["pkg"] not in seen and not is_proc_macro(dep["pkg"]):
                seen.add(dep["pkg"])
                todo.append(dep["pkg"])

    # UTF-8 with LF on every OS (the console code page of Windows cannot hold every text)
    sys.stdout.reconfigure(encoding="utf-8", newline="\n")
    out = sys.stdout
    out.write("Third-party software in the Puy executables (puy, puy-runtime, puy-stub)\n")
    out.write(f"for the target {target}\n\n")
    out.write("Puy itself is under the MIT License (see LICENSE); the data it includes is\n")
    out.write("listed in NOTICE. The executables also contain the crates below, each under\n")
    out.write("its own license.\n")
    given: dict[str, str] = {}
    missing = []
    for pid in sorted(linked, key=lambda p: (packages[p]["name"], packages[p]["version"])):
        package = packages[pid]
        name = f"{package['name']} {package['version']}"
        out.write("\n" + "=" * 78 + "\n")
        out.write(f"{name}\n")
        out.write(f"License: {package.get('license') or '(see the files below)'}\n")
        if package.get("repository"):
            out.write(f"Source: {package['repository']}\n")
        out.write("=" * 78 + "\n")
        files = license_files(package)
        if not files:
            missing.append(name)
            out.write("\n(The crate ships no license file; its license is the one named above.)\n")
        for path in files:
            text = path.read_text(encoding="utf-8", errors="replace").strip()
            out.write(f"\n--- {path.name} ---\n\n")
            if text in given:
                out.write(f"(The same text as {given[text]}.)\n")
            else:
                given[text] = f"{path.name} of {name}"
                out.write(text + "\n")
    if missing:
        print("note: no license file in " + ", ".join(missing), file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
