#!/usr/bin/env python3
"""Publish one verified Grimoria build and advance the stable OCI alias."""
import argparse
from dataclasses import dataclass
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import urllib.error
import urllib.parse
import urllib.request


SEMVER = re.compile(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)")
COMMIT = re.compile(r"[0-9a-f]{40}")
SHA256 = re.compile(r"sha256:[0-9a-f]{64}")
MISSING_MANIFEST = re.compile(r": (?:manifest unknown|name unknown)\b", re.IGNORECASE)
DESKTOP_ASSETS = {
    "linux": "Grimoria-Studio-Linux-x86_64.AppImage",
    "windows": "Grimoria-Studio-Windows-x86_64.exe",
}
PROVENANCE_NAME = "grimoria-provenance.json"


class ReleaseError(Exception):
    pass


def stable_version(value):
    match = SEMVER.fullmatch(value)
    if not match:
        raise ReleaseError(f"Expected a stable version MAJOR.MINOR.PATCH, received {value!r}")
    return tuple(map(int, match.groups()))


def file_digest(path):
    with path.open("rb") as stream:
        return "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()


@dataclass(frozen=True)
class Asset:
    path: Path
    digest: str
    size: int


def provenance(version, sha, digest, binaries):
    document = {
        "version": version,
        "revision": sha,
        "image_digest": digest,
        "assets": {
            asset.path.name: {"digest": asset.digest, "size": asset.size}
            for asset in binaries
        },
    }
    return (json.dumps(document, indent=2, sort_keys=True) + "\n").encode("utf-8")


def desktop_assets(root, version, sha):
    assets = []
    for platform, name in DESKTOP_ASSETS.items():
        folder = root / f"grimoria-studio-{platform}-x86_64"
        path = folder / name
        asset = Asset(path, file_digest(path), path.stat().st_size)
        checksum = asset.digest.removeprefix("sha256:")
        expected = {
            "version": version,
            "revision": sha,
            "platform": platform,
            "asset": name,
            "sha256": checksum,
        }
        metadata = json.loads((folder / "build.json").read_text(encoding="utf-8"))
        sums = (folder / "SHA256SUMS").read_text(encoding="utf-8").splitlines()
        if not asset.size or metadata != expected or sums != [f"{checksum}  {name}"]:
            raise ReleaseError(f"Desktop artifact does not match checksum or provenance: {name}")
        assets.append(asset)
    return assets


class RegistryImage:
    def __init__(self, archive, registry, version, sha, insecure):
        self.registry = registry
        self.version = version
        self.insecure = insecure
        self.tagged_version = f"docker://{registry}:{version}"
        if archive is None:
            self.source = None
            self.digest = self.manifest_digest(self.tagged_version, anonymous=True)
            labels = self.labels(f"docker://{registry}@{self.digest}", anonymous=True)
        else:
            if not archive.is_file():
                raise ReleaseError(f"Missing OCI archive: {archive}")
            self.source = "oci-archive:" + str(archive)
            self.digest = self.manifest_digest(self.source)
            labels = self.labels(self.source)
        if labels.get("org.opencontainers.image.version") != version:
            raise ReleaseError(f"OCI image does not match version {version}")
        if labels.get("org.opencontainers.image.revision") != sha:
            raise ReleaseError(f"OCI image does not match commit {sha}")

    def execute(self, *args, allow_missing=False):
        result = subprocess.run(
            ["skopeo", *args], stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=False
        )
        if result.returncode == 0:
            return result.stdout
        error = result.stderr.decode(errors="replace").strip()
        if allow_missing and MISSING_MANIFEST.search(error):
            return None
        raise ReleaseError(f"skopeo {args[0]} failed: {error}")

    def inspect(self, reference, option, *, allow_missing=False, anonymous=False):
        flags = []
        if reference.startswith("docker://"):
            if self.insecure:
                flags.append("--tls-verify=false")
            if anonymous:
                flags.append("--no-creds")
        return self.execute("inspect", option, *flags, reference, allow_missing=allow_missing)

    def manifest_digest(self, reference, **options):
        contents = self.inspect(reference, "--raw", **options)
        if contents is None:
            return None
        return "sha256:" + hashlib.sha256(contents).hexdigest()

    def labels(self, reference, **options):
        config = json.loads(self.inspect(reference, "--config", **options))
        return config["config"].get("Labels") or {}

    def copy(self, source, destination, *, anonymous=False):
        # The workflow verifies source provenance and pins the exact manifest bytes.
        flags = ["--src-no-creds"] if anonymous else []
        if self.insecure and destination.startswith("docker://"):
            flags.append("--dest-tls-verify=false")
        if self.insecure and source.startswith("docker://"):
            flags.append("--src-tls-verify=false")
        self.execute("copy", "--insecure-policy", "--all", "--preserve-digests",
                     *flags, source, destination)

    def require_public(self, reference):
        try:
            actual = self.manifest_digest(reference, anonymous=True)
        except ReleaseError as exc:
            raise ReleaseError(f"Cannot read {reference} anonymously; check package visibility. {exc}") from exc
        if actual != self.digest:
            raise ReleaseError(f"Unexpected anonymous manifest at {reference}: {actual}")

    def pull_version_anonymously(self):
        try:
            with tempfile.TemporaryDirectory(prefix="grimoria-oci-") as directory:
                layout = f"oci:{directory}:verified"
                self.copy(self.tagged_version, layout, anonymous=True)
                actual = self.manifest_digest(layout)
        except ReleaseError as exc:
            raise ReleaseError(
                f"Cannot pull {self.tagged_version} anonymously; check package visibility. {exc}"
            ) from exc
        if actual != self.digest:
            raise ReleaseError(f"Unexpected digest after anonymous OCI pull: {actual}")

    def stage(self):
        current = self.manifest_digest(self.tagged_version, allow_missing=True)
        if current is None:
            self.copy(self.source, self.tagged_version)
        elif current != self.digest:
            raise ReleaseError(
                f"Refusing to overwrite version tag {self.tagged_version}: {current}. "
                "See docs/pubblicazione.md for recovery when the candidate changes."
            )
        self.pull_version_anonymously()
        print(f"Verified public OCI version {self.version} at {self.digest}", flush=True)

    def promote(self):
        self.require_public(self.tagged_version)
        latest = f"docker://{self.registry}:latest"
        current = self.manifest_digest(latest, allow_missing=True)
        if current and current != self.digest:
            labels = self.labels(f"docker://{self.registry}@{current}")
            current_version = labels.get("org.opencontainers.image.version", "")
            if stable_version(current_version) > stable_version(self.version):
                print(f"Keeping newer OCI latest ({current_version})", flush=True)
                return
            if current_version == self.version:
                raise ReleaseError(f"OCI latest for {self.version} points to a different digest")
        if current != self.digest:
            self.copy(f"docker://{self.registry}@{self.digest}", latest)
        self.require_public(latest)
        print(f"Verified public OCI latest at {self.digest}", flush=True)


class Github:
    def __init__(self, repository, token):
        if not re.fullmatch(r"[a-zA-Z0-9-]+/[a-zA-Z0-9_.-]+", repository):
            raise ReleaseError(f"Invalid GitHub repository: {repository!r}")
        if not token:
            raise ReleaseError("GH_TOKEN is required to publish a GitHub Release")
        self.repository = repository
        self.token = token

    def request(self, method, path, *, payload=None, upload=None, missing_ok=False, download_size=None):
        host = "https://api.github.com"
        endpoint = f"/repos/{self.repository}{path}"
        headers = {
            "Accept": "application/vnd.github+json",
            "X-GitHub-Api-Version": "2022-11-28",
            "User-Agent": "grimoria-release",
        }
        data = None
        if upload:
            host = "https://uploads.github.com"
            headers["Content-Type"] = "application/octet-stream"
            headers["Content-Length"] = str(os.fstat(upload.fileno()).st_size)
            data = upload
        elif payload is not None:
            headers["Content-Type"] = "application/json"
            data = json.dumps(payload).encode()
        if download_size is not None:
            headers["Accept"] = "application/octet-stream"
        request = urllib.request.Request(host + endpoint, method=method, headers=headers, data=data)
        # urllib does not forward unredirected headers to a new location.
        request.add_unredirected_header("Authorization", f"Bearer {self.token}")
        try:
            with urllib.request.urlopen(request, timeout=120) as response:
                if download_size is not None:
                    return response.read(download_size + 1)
                return None if response.status == 204 else json.load(response)
        except urllib.error.HTTPError as exc:
            if missing_ok and exc.code == 404:
                return None
            try:
                error = json.load(exc).get("message", exc.reason)
            except (ValueError, AttributeError):
                error = exc.reason
            raise ReleaseError(f"GitHub {method} {path}: HTTP {exc.code}: {error}") from exc

    def paginated(self, path):
        result = []
        page = 1
        while True:
            batch = self.request("GET", f"{path}?per_page=100&page={page}")
            result.extend(batch)
            if len(batch) < 100:
                return result
            page += 1

    def list_releases(self):
        return self.paginated("/releases")

    def get_release(self, release_id):
        return self.request("GET", f"/releases/{release_id}")

    def tag_commit(self, tag):
        ref = self.request("GET", f"/git/ref/tags/{tag}", missing_ok=True)
        if ref is None:
            return None
        target = ref["object"]
        visited = set()
        while target["type"] == "tag" and target["sha"] not in visited:
            visited.add(target["sha"])
            target = self.request("GET", f"/git/tags/{target['sha']}")["object"]
        if target["type"] != "commit":
            raise ReleaseError(f"Git tag {tag} does not resolve to a commit")
        return target["sha"]

    def create_draft(self, tag, sha, body):
        return self.request("POST", "/releases", payload={
            "name": f"Grimoria {tag}",
            "tag_name": tag,
            "target_commitish": sha,
            "body": body,
            "draft": True,
            "prerelease": False,
        })

    def list_assets(self, release_id):
        return self.paginated(f"/releases/{release_id}/assets")

    def upload_asset(self, release, asset):
        endpoint = f"/releases/{release['id']}/assets?" + urllib.parse.urlencode({"name": asset.path.name})
        with asset.path.open("rb") as stream:
            self.request("POST", endpoint, upload=stream)

    def delete_asset(self, asset_id):
        self.request("DELETE", f"/releases/assets/{asset_id}")

    def download_asset(self, asset_id, size):
        return self.request("GET", f"/releases/assets/{asset_id}", download_size=size)

    def finalize(self, release_id, *, make_latest):
        self.request("PATCH", f"/releases/{release_id}", payload={
            "draft": False,
            "make_latest": str(make_latest).lower(),
        })


def notes(sha, digest, assets):
    checksums = "\n".join(f"- `{asset.path.name}`: `{asset.digest}`" for asset in assets)
    return f"Commit: `{sha}`\n\nImmagine OCI: `{digest}`\n\nSHA-256 degli eseguibili\n\n{checksums}\n"


def asset_index(remote_assets, names):
    by_name = {asset["name"]: asset for asset in remote_assets}
    if len(by_name) != len(remote_assets) or by_name.keys() - set(names):
        raise ReleaseError("Unexpected GitHub release assets")
    return by_name


def verify_asset(remote, local):
    if (remote is None or remote.get("state") != "uploaded"
            or remote.get("digest") != local.digest or remote.get("size") != local.size):
        raise ReleaseError(f"Missing or different GitHub asset: {local.path.name}")


def verify_assets(github, release_id, assets):
    by_name = asset_index(github.list_assets(release_id), (asset.path.name for asset in assets))
    for asset in assets:
        verify_asset(by_name.get(asset.path.name), asset)


def verify_published(release, tag):
    if release["tag_name"] != tag or release["draft"] or release["prerelease"]:
        raise ReleaseError(f"GitHub Release {tag} is not a published stable release")
    if release.get("immutable") is not True:
        raise ReleaseError(f"GitHub Release {tag} is not immutable")


def find_release(releases, tag):
    same_tag = [release for release in releases if release["tag_name"] == tag]
    if len(same_tag) > 1:
        raise ReleaseError(f"Multiple GitHub releases for {tag}")
    return same_tag[0] if same_tag else None


def has_newer_release(releases, tag):
    version = stable_version(tag[1:])
    return any(
        not other["draft"] and not other["prerelease"]
        and other["tag_name"].startswith("v") and SEMVER.fullmatch(other["tag_name"][1:])
        and stable_version(other["tag_name"][1:]) > version
        for other in releases
    )


def promote_if_current(image, tag, newer_release):
    if newer_release:
        print(f"A newer GitHub Release exists; keeping OCI latest while completing {tag}", flush=True)
    else:
        image.promote()


def resume_published(github, image, tag, sha):
    releases = github.list_releases()
    existing = find_release(releases, tag)
    if existing is None:
        raise ReleaseError(f"Missing published GitHub Release {tag}")
    release = github.get_release(existing["id"])
    verify_published(release, tag)
    if github.tag_commit(tag) != sha:
        raise ReleaseError(f"Git tag {tag} does not point to the source commit {sha}")

    expected_names = {*DESKTOP_ASSETS.values(), PROVENANCE_NAME}
    remote_assets = asset_index(github.list_assets(release["id"]), expected_names)
    if remote_assets.keys() != expected_names:
        raise ReleaseError(f"GitHub Release {tag} is missing expected assets")
    binaries = []
    for name in DESKTOP_ASSETS.values():
        asset = remote_assets[name]
        if (asset.get("state") != "uploaded" or not asset.get("size")
                or not SHA256.fullmatch(asset.get("digest") or "")):
            raise ReleaseError(f"Missing digest or size for GitHub asset: {name}")
        binaries.append(Asset(Path(name), asset["digest"], asset["size"]))
    expected = provenance(tag[1:], sha, image.digest, binaries)
    proof = remote_assets[PROVENANCE_NAME]
    verify_asset(proof, Asset(Path(PROVENANCE_NAME), "sha256:" + hashlib.sha256(expected).hexdigest(),
                              len(expected)))
    if github.download_asset(proof["id"], len(expected)) != expected:
        raise ReleaseError(f"GitHub Release {tag} has different provenance bytes")

    image.pull_version_anonymously()
    promote_if_current(image, tag, has_newer_release(releases, tag))


def publish(github, image, binaries, tag, sha):
    with tempfile.TemporaryDirectory(prefix="grimoria-release-") as directory:
        path = Path(directory, PROVENANCE_NAME)
        path.write_bytes(provenance(tag[1:], sha, image.digest, binaries))
        proof = Asset(path, file_digest(path), path.stat().st_size)
        publish_assets(github, image, [*binaries, proof], tag, sha, notes(sha, image.digest, binaries))


def publish_assets(github, image, assets, tag, sha, body):
    commit = github.tag_commit(tag)
    if commit not in (None, sha):
        raise ReleaseError(f"Existing Git tag {tag} points to {commit}, not {sha}")

    releases = github.list_releases()
    release = find_release(releases, tag) or github.create_draft(tag, sha, body)
    release_id = release["id"]
    if release["draft"]:
        if release["target_commitish"] != sha:
            raise ReleaseError(
                f"Existing draft {tag} targets {release['target_commitish']}, candidate is {sha}. "
                "See docs/pubblicazione.md for recovery when the candidate changes."
            )
        if release["prerelease"] or not release["body"].startswith(body):
            raise ReleaseError(f"Existing draft {tag} has different provenance")
        by_name = asset_index(github.list_assets(release_id), (asset.path.name for asset in assets))
        for asset in assets:
            existing = by_name.get(asset.path.name)
            if existing and existing["state"] == "starter" and existing["size"] == 0:
                github.delete_asset(existing["id"])
                existing = None
            if existing is None:
                github.upload_asset(release, asset)
            else:
                verify_asset(existing, asset)
    else:
        verify_published(release, tag)
        if commit != sha:
            raise ReleaseError(f"Published release has no verified Git tag {tag} at {sha}")

    verify_assets(github, release_id, assets)
    image.stage()

    newer_release = has_newer_release(releases, tag)
    if release["draft"]:
        github.finalize(release_id, make_latest=not newer_release)
    verify_published(github.get_release(release_id), tag)
    if github.tag_commit(tag) != sha:
        raise ReleaseError(f"Git tag {tag} does not point to the source commit {sha}")
    verify_assets(github, release_id, assets)

    promote_if_current(image, tag, newer_release)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    common = argparse.ArgumentParser(add_help=False)
    common.add_argument("--tag", required=True)
    common.add_argument("--sha", required=True)
    common.add_argument("--registry", required=True)
    common.add_argument("--insecure-registry", action="store_true", help="Allow local HTTP for rehearsal")
    commands = parser.add_subparsers(dest="command", required=True)
    for command in ("stage-oci", "promote-oci", "publish", "resume"):
        options = commands.add_parser(command, parents=[common])
        if command in ("publish", "resume"):
            options.add_argument("--repository", required=True)
        if command != "resume":
            options.add_argument("--archive", required=True, type=Path)
        if command == "publish":
            options.add_argument("--artifacts", required=True, type=Path)
    args = parser.parse_args()
    try:
        version = args.tag.removeprefix("v")
        if version == args.tag or not COMMIT.fullmatch(args.sha):
            raise ReleaseError("Expected tag vMAJOR.MINOR.PATCH and a full Git commit SHA")
        stable_version(version)
        archive = args.archive.resolve() if args.command != "resume" else None
        image = RegistryImage(archive, args.registry, version, args.sha, args.insecure_registry)
        if args.command == "publish":
            assets = desktop_assets(args.artifacts, version, args.sha)
            github = Github(args.repository, os.environ.get("GH_TOKEN"))
            publish(github, image, assets, args.tag, args.sha)
        elif args.command == "resume":
            github = Github(args.repository, os.environ.get("GH_TOKEN"))
            resume_published(github, image, args.tag, args.sha)
        elif args.command == "stage-oci":
            image.stage()
        else:
            image.promote()
    except (ReleaseError, OSError, ValueError, KeyError) as exc:
        print(f"Release failed: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
