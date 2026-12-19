#!/usr/bin/env python3
"""Print the release notes for VERSION from CHANGELOG."""

import sys
from pathlib import Path


def main(path: Path, version: str) -> int:
    lines = iter(path.read_text(encoding="utf-8").splitlines())
    for line in lines:
        if line == f"## {version}":
            break

    body = []
    for line in lines:
        if line.startswith("## "):
            break
        if body or line.strip():
            body.append(line)
    while body and not body[-1].strip():
        body.pop()
    if not body:
        print(f"CHANGELOG.md: no section for {version}", file=sys.stderr)
        return 1
    print("\n".join(body))
    return 0


if __name__ == "__main__":
    sys.exit(main(Path(sys.argv[1]), sys.argv[2]))
