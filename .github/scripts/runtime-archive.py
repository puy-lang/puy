#!/usr/bin/env python3
"""Make the archive of the runtime of one target for GitHub Releases.

Usage: python3 .github/scripts/runtime-archive.py VERSION TARGET BIN_DIR OUT_DIR

Writes OUT_DIR/puy-runtime-VERSION-TARGET.tar.gz with one folder, puy-runtime-VERSION-TARGET/,
that holds `puy-runtime` and `puy-stub` (with `.exe` for Windows) from BIN_DIR, `describe.json`
(what `puy-runtime --describe` writes, so that `puy` on another computer can check the runtime
without running it), and LICENSE, NOTICE and THIRD-PARTY-NOTICES from the working directory.
`puy build --target TARGET` and `puy toolchain install` fetch it into the toolchains of
PUY_HOME. The archive is a ustar tar in gzip on every target, which is what `puy` reads.

For the TARGETs of Linux that load shared libraries (`linux-x64-musl`, `linux-x64-gnu` and those of
arm64), the folder also holds the `puy` of BIN_DIR, linked as the runtime is, which `puy run` and
`puy test` hand such programs over to, and for musl its dynamic loader `ld-musl.so`, which starts
both. BIN_DIR holds the loader, and the `puy-stub` of the TARGET without a libc in its name.

For the TARGET `web`, BIN_DIR is the directory of `puy_runtime_web.wasm` (the browser runtime
built for wasm32-unknown-unknown) and `puy_stub_web.wasm` (the unpacker of
`puy build --compress`, built for the same target), and the folder holds them as
`puy-runtime.wasm` and `puy-stub.wasm` with the glue `puy.js`, the template of the page
`index.html` and the template of the page that opens from file:// `standalone.html`, which the
export and the Build of the Playground and `puy build --target web-standalone` fill (from crates/puy-runtime-web/js/), and the `describe.json` the
glue reads from the runtime with Node (`node` on the PATH, 22 or later).

Requires Python 3.9 or later. Run it on the computer of TARGET, which runs the runtime (any
computer with Node for `web`).
"""

import gzip
import io
import subprocess
import sys
import tarfile
from pathlib import Path


# The glue and the templates of the pages of the browser runtime
WEB_DIR = Path("crates/puy-runtime-web/js")

# Prints the description of the runtime given as the first argument, read by the glue given as
# the second (`describe` of puy.js)
WEB_DESCRIBE = """
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
const glue = await import(pathToFileURL(process.argv[2]).href);
process.stdout.write(await glue.describe(readFileSync(process.argv[1])));
"""


def runtime_files(target: str, bin_dir: Path) -> list:
    """The files of the runtime of TARGET in the archive: (name, bytes, mode)."""
    if target == "web":
        runtime = bin_dir / "puy_runtime_web.wasm"
        glue = WEB_DIR / "puy.js"
        description = subprocess.run(
            ["node", "--input-type=module", "-e", WEB_DESCRIBE, "--", str(runtime), str(glue)],
            check=True, capture_output=True,
        ).stdout
        return [
            ("puy-runtime.wasm", runtime.read_bytes(), 0o644),
            ("puy-stub.wasm", (bin_dir / "puy_stub_web.wasm").read_bytes(), 0o644),
            ("puy.js", glue.read_bytes(), 0o644),
            ("index.html", (WEB_DIR / "index.html").read_bytes(), 0o644),
            ("standalone.html", (WEB_DIR / "standalone.html").read_bytes(), 0o644),
            ("describe.json", description, 0o644),
        ]
    exe = ".exe" if target.startswith("windows-") else ""
    runtime = bin_dir / f"puy-runtime{exe}"
    loader = bin_dir / "ld-musl.so"
    command = [str(runtime), "--describe"]
    linked = []
    if target.endswith(("-musl", "-gnu")):
        linked.append(("puy", (bin_dir / "puy").read_bytes(), 0o755))
    if target.endswith("-musl"):
        linked.append((loader.name, loader.read_bytes(), 0o755))
        command.insert(0, str(loader))
    description = subprocess.run(command, check=True, capture_output=True).stdout
    return linked + [
        (f"puy-runtime{exe}", runtime.read_bytes(), 0o755),
        (f"puy-stub{exe}", (bin_dir / f"puy-stub{exe}").read_bytes(), 0o755),
        ("describe.json", description, 0o644),
    ]


def main() -> None:
    version, target, bin_dir, out_dir = sys.argv[1:]
    folder = f"puy-runtime-{version}-{target}"
    files = runtime_files(target, Path(bin_dir)) + [
        (name, Path(name).read_bytes(), 0o644)
        for name in ("LICENSE", "NOTICE", "THIRD-PARTY-NOTICES")]
    tar = io.BytesIO()
    with tarfile.open(fileobj=tar, mode="w", format=tarfile.USTAR_FORMAT) as archive:
        for name, data, mode in files:
            info = tarfile.TarInfo(f"{folder}/{name}")
            info.size = len(data)
            info.mode = mode
            archive.addfile(info, io.BytesIO(data))
    out = Path(out_dir) / f"{folder}.tar.gz"
    out.write_bytes(gzip.compress(tar.getvalue(), mtime=0))


if __name__ == "__main__":
    main()
