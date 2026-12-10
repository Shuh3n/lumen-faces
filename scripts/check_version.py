"""Check that every place that carries the app version agrees (and matches a tag).

Usage:
    python scripts/check_version.py [--tag v0.1.0]

Places: [workspace.package] in Cargo.toml, src-tauri/tauri.conf.json, ui/package.json.
"""

import argparse
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def versions() -> dict[str, str]:
    cargo = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    match = re.search(r"\[workspace\.package\][^\[]*?^version\s*=\s*\"([^\"]+)\"", cargo, re.S | re.M)
    if not match:
        sys.exit("Cargo.toml: [workspace.package] version not found")
    return {
        "Cargo.toml": match.group(1),
        "src-tauri/tauri.conf.json": json.loads((ROOT / "src-tauri/tauri.conf.json").read_text(encoding="utf-8"))["version"],
        "ui/package.json": json.loads((ROOT / "ui/package.json").read_text(encoding="utf-8"))["version"],
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--tag", help="release tag, e.g. v0.1.0")
    args = parser.parse_args()

    found = versions()
    for place, version in found.items():
        print(f"{version:10} {place}")
    if len(set(found.values())) != 1:
        print("FAILED: the versions differ", file=sys.stderr)
        return 1
    version = next(iter(found.values()))
    if args.tag and args.tag != f"v{version}":
        print(f"FAILED: tag {args.tag} does not match version {version}", file=sys.stderr)
        return 1
    print("ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
