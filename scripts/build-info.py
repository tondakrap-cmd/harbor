#!/usr/bin/env python3
"""Read one release identity for the native builders and their package tests."""
import argparse
import datetime
import hashlib
import json
import pathlib
import platform
import re
import subprocess

root = pathlib.Path(__file__).resolve().parent.parent


def command(*args):
    return subprocess.check_output(args, cwd=root, text=True).strip()


def release():
    metadata = json.loads(command("cargo", "metadata", "--locked", "--offline",
                                  "--no-deps", "--format-version", "1"))
    versions = {p["name"]: p["version"] for p in metadata["packages"]}
    version = versions["harbor-tui"]
    if versions["harbor-desktop"] != version or not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
        raise SystemExit("DEB and RPM require matching numeric X.Y.Z client versions.")
    revision = (root / "packaging/revision").read_text().strip()
    if not re.fullmatch(r"[1-9][0-9]*", revision):
        raise SystemExit("Expected a positive integer in packaging/revision.")
    return version, int(revision)


def digest(paths):
    result = hashlib.sha256()
    for path in sorted(paths):
        result.update(str(path.relative_to(root)).encode() + b"\0" + path.read_bytes())
    return result.hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--release", action="store_true", help="print VERSION-REVISION")
    mode.add_argument("output", nargs="?", type=pathlib.Path)
    args = parser.parse_args()
    version, revision = release()
    if args.release:
        print(f"{version}-{revision}")
        return
    paths = [root / name for name in ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml",
                                      "design/themes.json", "design/tui-themes.json")]
    paths.extend(p for p in (root / "crates").rglob("*") if p.is_file())
    info = {
        "version": version,
        "packaging_revision": revision,
        "source_sha256": digest(paths),
        "packaging_sha256": digest(p for p in (root / "packaging").rglob("*") if p.is_file()),
        "architecture": platform.machine(),
        "libc": platform.libc_ver(),
        "built_at_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
        "os_release": pathlib.Path("/etc/os-release").read_text(),
        "rustc": command("rustc", "--version"),
        "cargo": command("cargo", "--version"),
        "validation": "See docs/VALIDATION.md; building a package does not validate installation or runtime compatibility.",
    }
    args.output.write_text(json.dumps(info, indent=2) + "\n")


if __name__ == "__main__":
    main()
