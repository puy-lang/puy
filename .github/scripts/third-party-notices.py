#!/usr/bin/env python3
"""Write the notices of the third-party crates linked into the release executables.

Usage: python3 .github/scripts/third-party-notices.py RUST_TARGET [CRATE...] > THIRD-PARTY-NOTICES

Lists every crate that `puy`, `puy-runtime` and `puy-stub` (or the CRATEs given, such as
`puy-runtime-web` for the browser runtime) link for RUST_TARGET (the normal
dependencies, without build scripts' and procedural macros', which do not end up in the
executables), with its license expression and the license and notice files the crate ships.
A text already given for an earlier crate is referred to instead of repeated. The crates of
this repository are under the LICENSE next to this file in the archive.

Some crates build C sources whose notices are only in those sources. Those notices are copied
into notices/<crate>-<version>/ next to this script and written after the crate's license files;
when the build links another version of such a crate, a warning asks to copy them again.

Requires Python 3.9 or later and Cargo, and reads the crates Cargo has downloaded (it runs
`cargo metadata`, which downloads them when needed).
"""

import json
import re
import subprocess
import sys
from pathlib import Path

ROOTS = ["puy", "puy-runtime", "puy-stub"]
# The notices copied from the sources a crate bundles, in notices/<name>-<version>/
NOTICES = Path(__file__).parent / "notices"
# A semantic version, as Cargo writes it in the metadata
VERSION = re.compile(r"\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?(\+[0-9A-Za-z.-]+)?")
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


def bundled_notices(package: dict, versions: set[str]) -> list[Path]:
    """The notices copied for the sources the crate bundles. VERSIONS are all the versions
    of the crate the build links; when none of them has notices but another version does,
    warn that they must be copied again."""
    name, version = package["name"], package["version"]
    folder = NOTICES / f"{name}-{version}"
    if folder.is_dir():
        return sorted((p for p in folder.iterdir() if p.is_file()), key=lambda p: p.name)
    if NOTICES.is_dir() and not any((NOTICES / f"{name}-{v}").is_dir() for v in versions):
        for other in sorted(NOTICES.iterdir()):
            rest = other.name.removeprefix(f"{name}-")
            # The rest must be a whole version, not the tail of a longer crate name
            if other.is_dir() and rest != other.name and VERSION.fullmatch(rest):
                print(f"warning: notices/ has {other.name} but the build links "
                      f"{name} {version}; copy the notices again", file=sys.stderr)
    return []


def main() -> int:
    if len(sys.argv) < 2:
        print(__doc__.strip().splitlines()[2], file=sys.stderr)
        return 2
    target = sys.argv[1]
    roots = sys.argv[2:] or ROOTS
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
    todo = [by_name[name] for name in roots]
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
    out.write(f"Third-party software in the Puy executables ({', '.join(roots)})\n")
    out.write(f"for the target {target}\n\n")
    out.write("Puy itself is under the MIT License (see LICENSE); the data it includes is\n")
    out.write("listed in NOTICE. The executables also contain the crates below, each under\n")
    out.write("its own license.\n")
    given: dict[str, str] = {}
    versions: dict[str, set[str]] = {}
    for pid in linked:
        versions.setdefault(packages[pid]["name"], set()).add(packages[pid]["version"])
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
        sections = [(path, path.name) for path in files]
        bundled = bundled_notices(package, versions[package["name"]])
        sections += [(path, f"{path.name} (bundled sources)") for path in bundled]
        for path, title in sections:
            text = path.read_text(encoding="utf-8", errors="replace").strip()
            out.write(f"\n--- {title} ---\n\n")
            if text in given:
                out.write(f"(The same text as {given[text]}.)\n")
            else:
                given[text] = f"{title} of {name}"
                out.write(text + "\n")
    if missing:
        print("note: no license file in " + ", ".join(missing), file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
