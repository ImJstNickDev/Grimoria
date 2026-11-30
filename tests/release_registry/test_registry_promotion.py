"""Run the GHCR publisher against a disposable OCI registry."""

import hashlib
import io
import json
import shutil
import subprocess
import sys
import tarfile
import tempfile
import time
import unittest
import uuid
from dataclasses import dataclass
from pathlib import Path
from urllib.error import HTTPError, URLError
from urllib.request import Request, urlopen

from scripts.release_gate import select_candidate
from scripts.tests.test_publish_release import release
from scripts.tests.test_release_gate import FIRST, LAST, LATER, FakeGitHub, issue, run

ROOT = Path(__file__).resolve().parents[2]
PUBLISHER = ROOT / "scripts/publish-release.py"
REPOSITORY = "grimoria-test/grimoria"
MANIFEST_TYPE = "application/vnd.oci.image.manifest.v1+json"


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def json_bytes(data):
    return json.dumps(data, separators=(",", ":")).encode()


def add_file(archive, name, data):
    member = tarfile.TarInfo(name)
    member.size = len(data)
    archive.addfile(member, io.BytesIO(data))


@dataclass(frozen=True)
class Image:
    version: str
    revision: str
    archive: Path
    digest: str


def image_fixture(directory, version, revision):
    """Write a small OCI layout with a distinct manifest for each revision."""
    path = directory / f"{version}-{revision}.oci.tar"
    layer_file = io.BytesIO()
    with tarfile.open(fileobj=layer_file, mode="w") as layer:
        add_file(layer, "revision.txt", f"{revision}\n".encode())

    with tarfile.open(path, mode="w") as archive:
        # Match Buildx's directory headers so Skopeo can unpack the OCI layout as a normal user.
        for folder in ("blobs", "blobs/sha256"):
            member = tarfile.TarInfo(folder)
            member.type = tarfile.DIRTYPE
            member.mode = 0o755
            archive.addfile(member)

        def add_blob(media_type, data):
            checksum = digest(data)
            add_file(archive, f"blobs/{checksum.replace(':', '/')}", data)
            return {"mediaType": media_type, "digest": checksum, "size": len(data)}

        layer = add_blob("application/vnd.oci.image.layer.v1.tar", layer_file.getvalue())
        config = add_blob(
            "application/vnd.oci.image.config.v1+json",
            json_bytes(
                {
                    "architecture": "amd64",
                    "os": "linux",
                    "rootfs": {"type": "layers", "diff_ids": [layer["digest"]]},
                    "config": {
                        "Labels": {
                            "org.opencontainers.image.version": version,
                            "org.opencontainers.image.revision": revision,
                        }
                    },
                }
            ),
        )
        manifest = add_blob(
            MANIFEST_TYPE,
            json_bytes({"schemaVersion": 2, "mediaType": MANIFEST_TYPE, "config": config, "layers": [layer]}),
        )
        add_file(archive, "oci-layout", json_bytes({"imageLayoutVersion": "1.0.0"}))
        add_file(archive, "index.json", json_bytes({"schemaVersion": 2, "manifests": [manifest]}))
    return Image(version, revision, path, manifest["digest"])


def docker(*args, check=True):
    result = subprocess.run(["docker", *args], timeout=120, text=True, capture_output=True)
    if check and result.returncode:
        raise RuntimeError(f"docker {args[0]} exited {result.returncode}\n{result.stdout}{result.stderr}")
    return result


class Registry:
    def __init__(self, directory, cleanup):
        self.name = f"grimoria-release-{uuid.uuid4().hex[:12]}"
        self.config = directory / "registry.yml"
        self.port = None
        cleanup(docker, "volume", "rm", self.name, check=False)
        docker("volume", "create", self.name)
        cleanup(docker, "rm", "-f", self.name, check=False)
        self.start()

    @property
    def reference(self):
        return f"127.0.0.1:{self.port}/{REPOSITORY}"

    def start(self, readonly=False):
        self.config.write_text(
            "version: 0.1\n"
            "storage:\n"
            "  filesystem:\n"
            "    rootdirectory: /var/lib/registry\n"
            "  maintenance:\n"
            "    readonly:\n"
            f"      enabled: {str(readonly).lower()}\n"
            "http:\n"
            "  addr: :5000\n",
            encoding="utf-8",
        )
        mapping = f"127.0.0.1:{self.port or ''}:5000"
        docker(
            "run", "--detach", "--name", self.name, "--publish", mapping,
            "--mount", f"type=volume,source={self.name},target=/var/lib/registry",
            "--mount", f"type=bind,source={self.config},target=/etc/distribution/config.yml,readonly",
            "registry:3",
        )
        binding = docker("port", self.name, "5000/tcp", check=False).stdout.strip()
        if not binding:
            self.fail_to_start()
        self.port = int(binding.rsplit(":", 1)[1])

        deadline = time.monotonic() + 15
        while time.monotonic() < deadline:
            try:
                with urlopen(f"http://127.0.0.1:{self.port}/v2/", timeout=1):
                    return
            except HTTPError as error:
                error.close()
            except (URLError, ConnectionError, TimeoutError):
                pass
            time.sleep(0.1)
        self.fail_to_start()

    def fail_to_start(self):
        logs = docker("logs", self.name, check=False)
        raise AssertionError(f"Registry {self.name} is unavailable\n{logs.stdout}{logs.stderr}")

    def set_readonly(self, readonly):
        docker("rm", "-f", self.name)
        self.start(readonly)

    def manifest_digest(self, tag):
        request = Request(
            f"http://127.0.0.1:{self.port}/v2/{REPOSITORY}/manifests/{tag}",
            headers={"Accept": MANIFEST_TYPE},
        )
        try:
            with urlopen(request, timeout=5) as response:
                checksum = digest(response.read())
                if response.headers["Docker-Content-Digest"] != checksum:
                    raise AssertionError(f"Registry reports a different digest for {request.full_url}")
                return checksum
        except HTTPError as error:
            error.close()
            if error.code == 404:
                return None
            raise


class ReleaseRepository(FakeGitHub):
    def __init__(self):
        super().__init__()
        self.assets = {}
        self.latest = None
        self.fail_finalize = False

    def create_draft(self, tag, sha, body):
        release_id = len(self.releases) + 1
        draft = {
            "id": release_id, "tag_name": tag, "target_commitish": sha,
            "draft": True, "prerelease": False, "immutable": False, "body": body,
        }
        self.releases[tag] = draft
        self.assets[release_id] = []
        return draft

    def list_assets(self, release_id):
        return [asset.copy() for asset in self.assets[release_id]]

    def upload_asset(self, draft, asset):
        assets = self.assets[draft["id"]]
        data = asset.path.read_bytes()
        assets.append({
            "id": len(assets) + 1, "name": asset.path.name, "state": "uploaded",
            "digest": digest(data), "size": len(data), "data": data,
        })

    def get_release(self, release_id):
        return next(item for item in self.releases.values() if item["id"] == release_id)

    def provenance(self, published):
        proof = next(
            asset for asset in self.assets[published["id"]]
            if asset["name"] == release.PROVENANCE_NAME
        )
        return json.loads(proof["data"])

    def finalize(self, release_id, *, make_latest):
        if self.fail_finalize:
            raise release.ReleaseError("fixture: GitHub finalization unavailable")
        draft = self.get_release(release_id)
        draft.update(draft=False, immutable=True)
        tag = draft["tag_name"]
        self.tags[tag] = draft["target_commitish"]
        if make_latest:
            self.latest = tag


class RegistryPromotionTests(unittest.TestCase):
    def setUp(self):
        self.assertIsNotNone(shutil.which("skopeo"), "Install skopeo to run the registry integration test")
        directory = Path(self.enterContext(tempfile.TemporaryDirectory(prefix="grimoria-release-")))
        self.old = image_fixture(directory, "0.1.9", "a" * 40)
        self.new = image_fixture(directory, "0.1.10", "b" * 40)
        self.conflict = image_fixture(directory, self.new.version, "c" * 40)
        self.registry = Registry(directory, self.addCleanup)

    def publish(self, command, image, *, succeeds=True):
        result = subprocess.run(
            [
                sys.executable, str(PUBLISHER), command,
                "--tag", f"v{image.version}",
                "--sha", image.revision,
                "--archive", str(image.archive),
                "--registry", self.registry.reference,
                "--insecure-registry",
            ],
            cwd=ROOT, timeout=120, text=True, capture_output=True,
        )
        message = f"{command} v{image.version} exited {result.returncode}\n{result.stdout}{result.stderr}"
        self.assertEqual(result.returncode == 0, succeeds, message)

    def assert_tag(self, tag, checksum):
        self.assertEqual(self.registry.manifest_digest(tag), checksum, f"Anonymous read of tag {tag}")

    def test_partial_publication_resumes_without_overwriting_or_rolling_back_latest(self):
        self.publish("stage-oci", self.old)
        self.assert_tag(self.old.version, self.old.digest)
        self.assert_tag("latest", None)
        self.publish("promote-oci", self.old)
        self.assert_tag("latest", self.old.digest)

        self.registry.set_readonly(True)
        self.publish("stage-oci", self.new, succeeds=False)
        self.assert_tag(self.new.version, None)
        self.publish("promote-oci", self.new, succeeds=False)
        self.assert_tag("latest", self.old.digest)

        self.registry.set_readonly(False)
        self.publish("stage-oci", self.new)
        self.assert_tag(self.new.version, self.new.digest)
        self.assert_tag("latest", self.old.digest)

        # A retry must reuse the stable tag even when registry writes fail.
        self.registry.set_readonly(True)
        self.publish("stage-oci", self.new)
        self.publish("promote-oci", self.new, succeeds=False)
        self.assert_tag(self.new.version, self.new.digest)
        self.assert_tag("latest", self.old.digest)

        self.registry.set_readonly(False)
        self.publish("stage-oci", self.new)
        self.publish("promote-oci", self.new)
        self.assert_tag("latest", self.new.digest)
        self.publish("stage-oci", self.old)
        self.publish("promote-oci", self.old)
        self.publish("stage-oci", self.conflict, succeeds=False)
        self.assert_tag(self.old.version, self.old.digest)
        self.assert_tag(self.new.version, self.new.digest)
        self.assert_tag("latest", self.new.digest)

        self.registry.set_readonly(True)
        self.publish("stage-oci", self.new)
        self.publish("promote-oci", self.new)
        self.assert_tag("latest", self.new.digest)

    def assert_recovery_uses_the_same_milestone(self, *, oci_staged):
        directory = self.old.archive.parent
        repository = ReleaseRepository()
        history = [LATER, LAST, FIRST]

        def publish_candidate(tag, sha):
            image = image_fixture(directory, tag[1:], sha)
            registry = release.RegistryImage(image.archive, self.registry.reference, image.version, sha, True)
            folder = directory / tag / sha
            folder.mkdir(parents=True, exist_ok=True)
            assets = []
            for name in release.DESKTOP_ASSETS.values():
                path = folder / name
                data = f"{name} built at {sha}\n".encode()
                path.write_bytes(data)
                assets.append(release.Asset(path, digest(data), len(data)))
            release.publish(repository, registry, assets, tag, sha)
            return image.digest

        previous_digest = publish_candidate("v0.0.1", FIRST)
        original = select_candidate(repository, history)
        self.assertEqual((original.tag, original.sha), ("v0.1.0", LAST))
        if oci_staged:
            repository.fail_finalize = True
        else:
            self.registry.set_readonly(True)
        with self.assertRaises(release.ReleaseError):
            publish_candidate(original.tag, original.sha)
        draft = repository.releases[original.tag].copy()
        assets = repository.list_assets(draft["id"])
        obsolete_digest = self.registry.manifest_digest(original.version)
        self.assertEqual(obsolete_digest is not None, oci_staged)
        self.assertTrue(draft["draft"])
        self.assertEqual(len(assets), 3)
        self.assertIsNone(repository.tag_commit(original.tag))
        self.assert_tag("latest", previous_digest)
        if oci_staged:
            repository.fail_finalize = False
        else:
            self.registry.set_readonly(False)

        milestone = repository.versions[0]
        milestone["closed"]["totalCount"] = 3
        repository.members[1].append(issue(3, LATER))
        repository.runs[("ci.yml", "push", LATER)] = [run(14, "push", "main", LATER)]
        repository.jobs[14] = [repository.job("Fondamenta", LATER)]
        repository.runs[("pr-contract.yml", "pull_request", "3" * 40)] = [
            run(15, "pull_request", "work-3", "3" * 40)
        ]
        repository.jobs[15] = [repository.job("Contratto PR", "3" * 40)]
        self.assertIsNone(select_candidate(repository, history, expected_tag=original.tag, expected_sha=original.sha))
        current = select_candidate(repository, history)
        self.assertEqual((current.tag, current.sha), (original.tag, LATER))
        with self.assertRaisesRegex(release.ReleaseError, "docs/pubblicazione.md"):
            publish_candidate(current.tag, current.sha)
        self.assert_tag("latest", previous_digest)

        milestone["title"] = "v0.1.1"
        self.assertIsNone(select_candidate(repository, history, resume_tag=original.tag))
        repository.jobs[11][0]["conclusion"] = "failure"
        self.assertIsNone(select_candidate(repository, history, resume_tag="v0.1.1"))
        repository.jobs[11][0]["conclusion"] = "success"
        replacement = select_candidate(repository, history, resume_tag="v0.1.1")
        self.assertEqual((replacement.tag, replacement.sha, replacement.milestone), ("v0.1.1", LATER, 1))
        self.assertEqual((replacement.ci_run, replacement.pr_runs), (14, ((101, 11), (102, 12), (103, 15))))
        self.assertEqual(
            select_candidate(repository, history, resume_tag=replacement.tag,
                             expected_tag=replacement.tag, expected_sha=replacement.sha),
            replacement,
        )
        replacement_digest = publish_candidate(replacement.tag, replacement.sha)
        self.assert_tag(replacement.version, replacement_digest)
        self.assert_tag("latest", replacement_digest)
        self.assertEqual(repository.latest, replacement.tag)
        self.assertEqual(repository.tag_commit(replacement.tag), LATER)
        self.assertTrue(repository.releases[replacement.tag]["immutable"])
        self.assertEqual(repository.releases[original.tag], draft)
        self.assertEqual(repository.list_assets(draft["id"]), assets)
        self.assert_tag(original.version, obsolete_digest)
        self.assert_tag("0.0.1", previous_digest)
        self.assertIsNone(select_candidate(repository, history))

    def test_recover_after_milestone_moves_with_only_a_draft(self):
        self.assert_recovery_uses_the_same_milestone(oci_staged=False)

    def test_recover_after_milestone_moves_with_draft_and_oci_tag(self):
        self.assert_recovery_uses_the_same_milestone(oci_staged=True)


if __name__ == "__main__":
    unittest.main()
