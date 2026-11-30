"""Build and verify the desktop artifacts against their embedded build identity."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[3]
STUDIO = ROOT / "apps/studio"
ARTIFACTS = {
    "linux": ("appimage", "*.AppImage", "Grimoria-Studio-Linux-x86_64.AppImage"),
    "windows": ("nsis", "*-setup.exe", "Grimoria-Studio-Windows-x86_64.exe"),
}
SEMVER = re.compile(
    r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)"
    r"(?:-(?:0|[1-9][0-9]*|[0-9]*[A-Za-z-][0-9A-Za-z-]*)"
    r"(?:\.(?:0|[1-9][0-9]*|[0-9]*[A-Za-z-][0-9A-Za-z-]*))*)?"
    r"(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?"
)


def identity(version, revision):
    if not SEMVER.fullmatch(version):
        raise SystemExit(f"Invalid Studio version: {version!r}")
    head = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    if not re.fullmatch(r"[0-9a-f]{40}", revision) or revision != head:
        raise SystemExit(f"Requested Studio revision {revision!r} does not match checkout {head}")


def config(path, version):
    path.write_text(json.dumps({"version": version}), encoding="utf-8")


def stage(directory, platform):
    bundle, pattern, filename = ARTIFACTS[platform]
    candidates = sorted((STUDIO / "src-tauri/target/release/bundle" / bundle).glob(pattern))
    if len(candidates) != 1:
        raise SystemExit(f"Expected a single {bundle} package, found {candidates}")
    directory.mkdir(parents=True, exist_ok=True)
    shutil.copy2(candidates[0], directory / filename)


def provenance(directory, platform, version, revision):
    _, _, filename = ARTIFACTS[platform]
    with (directory / filename).open("rb") as asset:
        digest = hashlib.file_digest(asset, "sha256").hexdigest()
    manifest = {
        "version": version,
        "revision": revision,
        "platform": platform,
        "asset": filename,
        "sha256": digest,
    }
    (directory / "SHA256SUMS").write_bytes(f"{digest}  {filename}\n".encode("ascii"))
    (directory / "build.json").write_bytes((json.dumps(manifest, indent=2) + "\n").encode("utf-8"))
    print(json.dumps(manifest, indent=2))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action", required=True)
    setup = sub.add_parser("configure")
    setup.add_argument("--config", required=True, type=Path)
    staging = sub.add_parser("stage")
    manifest = sub.add_parser("provenance")
    for command in (staging, manifest):
        command.add_argument("--platform", required=True, choices=ARTIFACTS)
        command.add_argument("--directory", required=True, type=Path)
    for command in (setup, manifest):
        command.add_argument("--version", required=True)
        command.add_argument("--revision", required=True)
    args = parser.parse_args()

    if args.action == "configure":
        identity(args.version, args.revision)
        config(args.config, args.version)
    elif args.action == "stage":
        stage(args.directory, args.platform)
    else:
        identity(args.version, args.revision)
        provenance(args.directory, args.platform, args.version, args.revision)


if __name__ == "__main__":
    main()
