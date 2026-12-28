#!/usr/bin/env python3
"""Write the notices of the third-party crates linked into the release executables.

Usage: python3 .github/scripts/third-party-notices.py [--crates-only] RUST_TARGET [CRATE...] > THIRD-PARTY-NOTICES

Lists every crate that `puy`, `puy-runtime` and `puy-stub` (or the CRATEs given, such as
`puy-runtime-web` for the browser runtime) link for RUST_TARGET (the normal
dependencies, without build scripts' and procedural macros', which do not end up in the
executables), with its license expression and the license and notice files the crate ships.
A text already given for an earlier crate is referred to instead of repeated. The crates of
this repository are under the LICENSE next to this file in the archive.

Some crates build C sources whose notices are only in those sources. Those notices are copied
into notices/<crate>-<version>/ next to this script and written after the crate's license files;
when the build links another version of such a crate, a warning asks to copy them again.

What the Rust toolchain itself puts into the executables comes after the crates: the standard
library with the crates it is built from, and for Linux LLVM's libunwind and the static musl.
`puy-stub` is linked with musl for every Linux target, so a glibc target has them too. The
notices of Rust are read from the toolchain in use (the component `rust-src` has the sources of
its version), so they follow the version of Rust. The toolchain does not have those of musl: they
are copied into notices/musl-<version>/, and the version is read from the `libc.a` of the
toolchain. When a notice is missing or is of another version, the script fails.
`--crates-only` leaves this part out (for checking the crates without the component).

Requires Python 3.9 or later and Cargo, and reads the crates Cargo has downloaded (it runs
`cargo metadata`, which downloads them when needed).
"""

import html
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
# The parts of the standard library in Rust's own tree that ship license files, under library/
# of `rust-src`
STD_PARTS = ["backtrace", "compiler-builtins", "compiler-builtins/libm", "portable-simd", "stdarch"]


class Failure(Exception):
    """A notice that must be in the file cannot be given."""


def files_in(folder: Path) -> list[Path]:
    """The license and notice files of a folder."""
    if not folder.is_dir():
        return []
    return sorted((p for p in folder.iterdir()
                   if p.is_file() and p.name.lower().startswith(PREFIXES)),
                  key=lambda p: p.name.lower())


def license_files(package: dict) -> list[Path]:
    root = Path(package["manifest_path"]).parent
    found = set(files_in(root))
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


def output(*cmd: str) -> str:
    return subprocess.run(cmd, check=True, capture_output=True, text=True).stdout


def musl_target(target: str) -> str:
    """The target of the static musl for the computer of a Linux target."""
    return f"{target.split('-')[0]}-unknown-linux-musl"


def linked_crates(target: str, roots: list[str]) -> dict[str, dict]:
    """The packages outside this repository that ROOTS link for TARGET, by their id."""
    metadata = json.loads(output("cargo", "metadata", "--format-version", "1", "--locked",
                                 "--filter-platform", target))
    packages = {p["id"]: p for p in metadata["packages"]}
    members = set(metadata["workspace_members"])
    nodes = {n["id"]: n for n in metadata["resolve"]["nodes"]}
    by_name = {packages[m]["name"]: m for m in members}

    def is_proc_macro(pid: str) -> bool:
        return any("proc-macro" in t["kind"] for t in packages[pid]["targets"])

    # The normal dependencies reachable from the roots
    linked: dict[str, dict] = {}
    todo = [by_name[name] for name in roots]
    seen = set(todo)
    while todo:
        pid = todo.pop()
        if pid not in members:
            linked[pid] = packages[pid]
        for dep in nodes[pid]["deps"]:
            normal = any(k["kind"] is None for k in dep["dep_kinds"])
            if normal and dep["pkg"] not in seen and not is_proc_macro(dep["pkg"]):
                seen.add(dep["pkg"])
                todo.append(dep["pkg"])
    return linked


def target_libraries(sysroot: Path, target: str) -> Path:
    folder = sysroot / "lib/rustlib" / target / "lib"
    if not folder.is_dir():
        raise Failure(f"the toolchain does not have the target {target}; "
                      f"run `rustup target add {target}`")
    return folder


def library_name(folder: "Path | None", name: str) -> str:
    """The name the library of a crate is compiled under: that of `[lib]` in the manifest in
    FOLDER (none for the crates of Rust's own tree), or else the crate's NAME."""
    manifest = folder / "Cargo.toml" if folder else None
    text = manifest.read_text(encoding="utf-8") if manifest and manifest.is_file() else ""
    named = re.search(r'^\[lib\]\n(?:[^\[\n].*\n|\n)*?name = "(.*)"$', text, re.M)
    return (named[1] if named else name).replace("-", "_")


def std_crates(sysroot: Path, library: Path, target: str) -> list[str]:
    """The crates from crates.io, as <name>-<version>, that `std` is built from for TARGET: those
    it reaches in the Cargo.lock of the standard library and that the toolchain has a compiled
    library of. The crates only `test` and `proc_macro` use are not reached."""
    # Read without `tomllib`, which needs Python 3.11: Cargo writes the file in one form. A
    # dependency is `<name>`, or `<name> <version>` when the file has two versions of the crate
    packages: dict[str, tuple[str, str, list[str]]] = {}
    known = set()
    for block in (library / "Cargo.lock").read_text(encoding="utf-8").split("[[package]]")[1:]:
        fields = dict(re.findall(r'^(name|version|source) = "(.*)"$', block, re.M))
        name, version = fields["name"], fields["version"]
        listed = re.search(r"^dependencies = \[(.*?)^\]", block, re.M | re.S)
        dependencies = re.findall(r'"([^" ]+(?: [^" ]+)?)[^"]*"', listed[1]) if listed else []
        crate = f"{name}-{version}" if "source" in fields else ""
        compiled_as = library_name(library / "vendor" / crate if crate else None, name)
        known.add(compiled_as)
        packages[name] = packages[f"{name} {version}"] = (compiled_as, crate, dependencies)
    compiled = {re.sub(r"^lib(.+)-[0-9a-f]+\.rlib$", r"\1", p.name)
                for p in target_libraries(sysroot, target).glob("*.rlib")}
    if compiled - known:
        # A crate skipped below for its name would leave its notices out
        raise Failure(f"no crate in {library / 'Cargo.lock'} for the compiled "
                      f"{', '.join(sorted(compiled - known))} of {target}")
    found = []
    todo = ["std"]
    seen = {"std"}
    while todo:
        key = todo.pop()
        if key not in packages:
            raise Failure(f"no `{key}` in {library / 'Cargo.lock'}")
        compiled_as, crate, dependencies = packages[key]
        if compiled_as not in compiled:
            continue
        if crate:
            found.append(crate)
        new = set(dependencies) - seen
        seen |= new
        todo.extend(new)
    return sorted(found)


def std_in_tree(sysroot: Path) -> list[tuple[str, str]]:
    """What the toolchain says of the files in Rust's own tree (their copyrights, with those of the
    Unicode data and the channels taken from Crossbeam), and the licenses it names there."""
    doc = sysroot / "share/doc/rust"
    path = doc / "COPYRIGHT-library.html"
    page = path.read_text(encoding="utf-8") if path.is_file() else ""
    part = re.search(r'<h2 id="in-tree-files">(.*?)<h2 ', page, re.S)
    if not part:
        raise Failure(f"no notices of the files of the standard library in {path}")
    text = html.unescape(re.sub(r"<[^>]+>", "", part[1]))
    lines = [line.strip() for line in text.splitlines() if line.strip()]
    text = "\n".join(("\n" if line.startswith("File/Directory:") else "") + line for line in lines)
    names = set()
    for line in lines:
        if line.startswith("License:"):
            names |= set(re.findall(r"[A-Za-z0-9.-]+", line[len("License:"):])) - {"AND", "OR", "WITH"}
    if "Unicode-3.0" not in names:
        raise Failure(f"{path} does not name the license of the Unicode data")
    texts = [(text, path.name)]
    for name in sorted(names):
        file = doc / "licenses" / f"{name}.txt"
        if not file.is_file():
            raise Failure(f"no text of the license {name} in {file.parent}")
        texts.append((read(file), file.name))
    return texts


def musl_version(sysroot: Path, target: str) -> str:
    """The version of the musl the toolchain links for TARGET, from the string in its libc.a."""
    path = target_libraries(sysroot, target) / "self-contained/libc.a"
    found = set(re.findall(rb"\0(1\.\d+\.\d+)\0", path.read_bytes())) if path.is_file() else set()
    if len(found) != 1:
        raise Failure(f"cannot tell the version of musl from {path}")
    return found.pop().decode()


def read(path: Path) -> str:
    return path.read_text(encoding="utf-8", errors="replace").strip()


class Notices:
    """Writes the entries. A text already given is referred to instead of repeated."""

    def __init__(self, out) -> None:
        self.out = out
        self.given: dict[str, str] = {}

    def entry(self, name: str, about: list[str], texts: list[tuple[str, str]]) -> None:
        """An entry with the lines ABOUT it and its TEXTS, each with its title."""
        self.out.write("\n" + "=" * 78 + "\n")
        self.out.write("".join(line + "\n" for line in [name, *about]))
        self.out.write("=" * 78 + "\n")
        for text, title in texts:
            self.out.write(f"\n--- {title} ---\n\n")
            if text in self.given:
                self.out.write(f"(The same text as {self.given[text]}.)\n")
            else:
                self.given[text] = f"{title} of {name}"
                self.out.write(text + "\n")


def write_crates(notices: Notices, linked: dict[str, dict]) -> None:
    versions: dict[str, set[str]] = {}
    for package in linked.values():
        versions.setdefault(package["name"], set()).add(package["version"])
    missing = []
    for package in sorted(linked.values(), key=lambda p: (p["name"], p["version"])):
        name = f"{package['name']} {package['version']}"
        about = [f"License: {package.get('license') or '(see the files below)'}"]
        if package.get("repository"):
            about.append(f"Source: {package['repository']}")
        files = license_files(package)
        texts = [(read(path), path.name) for path in files]
        texts += [(read(path), f"{path.name} (bundled sources)")
                  for path in bundled_notices(package, versions[package["name"]])]
        notices.entry(name, about, texts)
        if not files:
            missing.append(name)
            notices.out.write(
                "\n(The crate ships no license file; its license is the one named above.)\n")
    if missing:
        print("note: no license file in " + ", ".join(missing), file=sys.stderr)


def write_toolchain(notices: Notices, target: str) -> None:
    """What the Rust toolchain links into the executables for TARGET."""
    sysroot = Path(output("rustc", "--print", "sysroot").strip())
    release = re.search(r"^release: (.+)$", output("rustc", "-vV"), re.M)[1]
    source = sysroot / "lib/rustlib/src/rust"
    library = source / "library"
    if not library.is_dir():
        raise Failure("the toolchain does not have the sources of the standard library; "
                      "run `rustup component add rust-src`")

    texts = std_in_tree(sysroot)
    for part in STD_PARTS:
        files = files_in(library / part)
        if not files:
            raise Failure(f"no license file in {library / part}")
        texts += [(read(path), f"library/{part}/{path.name}") for path in files]
    notices.entry(f"The Rust standard library {release}",
                  ["License: MIT OR Apache-2.0 (parts of it under those named below)",
                   "Source: https://github.com/rust-lang/rust"], texts)

    linux = "-linux-" in target
    # A glibc target has the stub, which is linked with musl
    crates = set(std_crates(sysroot, library, target))
    if linux:
        crates |= set(std_crates(sysroot, library, musl_target(target)))
    for crate in sorted(crates):
        folder = library / "vendor" / crate
        files = files_in(folder)
        if not files:
            raise Failure(f"no license file in {folder}")
        manifest = (folder / "Cargo.toml").read_text(encoding="utf-8")
        fields = dict(re.findall(r'^(license|repository) = "(.*)"$', manifest, re.M))
        about = [f"License: {fields.get('license', '(see the files below)')}"]
        if "repository" in fields:
            about.append(f"Source: {fields['repository']}")
        name = VERSION.search(crate)
        notices.entry(f"{crate[:name.start() - 1]} {name[0]} (in the Rust standard library)",
                      about, [(read(path), path.name) for path in files])

    if linux:
        unwind = files_in(source / "src/llvm-project/libunwind")
        if not unwind:
            raise Failure(f"no license file of libunwind in {source}")
        notices.entry(f"LLVM libunwind (of Rust {release})",
                      ["License: Apache-2.0 WITH LLVM-exception",
                       "Source: https://github.com/llvm/llvm-project"],
                      [(read(path), path.name) for path in unwind])
        version = musl_version(sysroot, musl_target(target))
        folder = NOTICES / f"musl-{version}"
        if not folder.is_dir():
            raise Failure(f"Rust {release} links musl {version}, but there is no notices/"
                          f"{folder.name}; copy the notices from the sources of that version")
        notices.entry(f"musl {version}", ["License: MIT", "Source: https://musl.libc.org/"],
                      [(read(path), path.name) for path in sorted(folder.iterdir())])


def main() -> int:
    args = sys.argv[1:]
    crates_only = "--crates-only" in args
    if crates_only:
        args.remove("--crates-only")
    if not args or args[0].startswith("-"):
        print(__doc__.strip().splitlines()[2], file=sys.stderr)
        return 2
    target = args[0]
    roots = args[1:] or ROOTS
    linked: dict[str, dict] = {}
    for root in roots:
        # The stub is linked with musl for the glibc targets too
        built_for = musl_target(target) if root == "puy-stub" and "-linux-" in target else target
        linked.update(linked_crates(built_for, [root]))

    # UTF-8 with LF on every OS (the console code page of Windows cannot hold every text)
    sys.stdout.reconfigure(encoding="utf-8", newline="\n")
    out = sys.stdout
    out.write(f"Third-party software in the Puy executables ({', '.join(roots)})\n")
    out.write(f"for the target {target}\n\n")
    out.write("Puy itself is under the MIT License (see LICENSE); the data it includes is\n")
    if crates_only:
        out.write("listed in NOTICE. The executables also contain the crates below, each under\n")
        out.write("its own license.\n")
    else:
        out.write("listed in NOTICE. The executables also contain the crates below, and after them\n")
        out.write("what the Rust toolchain links into them, each under its own license.\n")
    notices = Notices(out)
    write_crates(notices, linked)
    if not crates_only:
        try:
            write_toolchain(notices, target)
        except Failure as failure:
            print(f"error: {failure}", file=sys.stderr)
            return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
