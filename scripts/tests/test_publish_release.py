"""Release orchestration tests. The GitHub adapter is replaced at the network boundary."""
import importlib.machinery
import importlib.util
import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, call

loader = importlib.machinery.SourceFileLoader(
    "publish_release", str(Path(__file__).resolve().parents[1] / "publish-release.py")
)
spec = importlib.util.spec_from_loader(loader.name, loader)
release = importlib.util.module_from_spec(spec)
sys.modules[loader.name] = release
loader.exec_module(release)

TAG = "v0.1.0"
SHA = "a" * 40
DIGEST = "sha256:" + "b" * 64


class PublicationTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        assets = []
        for name in release.DESKTOP_ASSETS.values():
            asset = Path(temp.name, name)
            asset.write_bytes(name.encode())
            assets.append(release.Asset(asset, release.file_digest(asset), asset.stat().st_size))
        self.assets = assets
        self.manifest = release.provenance(TAG[1:], SHA, DIGEST, self.assets)
        path = Path(temp.name, release.PROVENANCE_NAME)
        path.write_bytes(self.manifest)
        self.provenance_asset = release.Asset(path, release.file_digest(path), path.stat().st_size)
        self.image = Mock(digest=DIGEST)
        self.github = Mock()
        self.github.tag_commit.return_value = None
        self.github.list_releases.return_value = []
        self.github.list_assets.return_value = []
        self.draft = {
            "id": 32, "tag_name": TAG, "target_commitish": SHA, "draft": True,
            "prerelease": False, "immutable": False,
            "body": release.notes(SHA, DIGEST, self.assets),
        }
        self.github.create_draft.return_value = self.draft

    def remote_assets(self):
        return [
            {"id": 102 + i, "name": a.path.name, "digest": a.digest, "size": a.size, "state": "uploaded"}
            for i, a in enumerate([*self.assets, self.provenance_asset])
        ]

    def publish(self):
        release.publish(self.github, self.image, self.assets, TAG, SHA)

    def test_published_provenance_records_version_revision_and_every_binary(self):
        self.assertEqual(json.loads(self.manifest), {
            "version": "0.1.0",
            "revision": SHA,
            "image_digest": DIGEST,
            "assets": {
                asset.path.name: {"digest": asset.digest, "size": asset.size}
                for asset in self.assets
            },
        })

    def test_missing_uploaded_asset_leaves_draft_unpublished(self):
        self.github.list_assets.side_effect = [[], self.remote_assets()[:1]]
        with self.assertRaisesRegex(release.ReleaseError, "asset"):
            self.publish()
        self.assertEqual(self.github.upload_asset.call_count, 3)
        self.github.finalize.assert_not_called()
        self.image.stage.assert_not_called()
        self.image.promote.assert_not_called()

    def test_registry_failure_leaves_draft_unpublished(self):
        self.github.list_assets.side_effect = [[], self.remote_assets()]
        self.image.stage.side_effect = release.ReleaseError("registry unavailable")
        with self.assertRaisesRegex(release.ReleaseError, "registry"):
            self.publish()
        self.github.finalize.assert_not_called()
        self.image.promote.assert_not_called()

    def test_draft_retry_keeps_uploaded_bytes_and_removes_only_empty_starter(self):
        self.github.list_releases.return_value = [self.draft]
        starter = {"id": 99, "name": release.DESKTOP_ASSETS["windows"], "state": "starter", "size": 0}
        remote_assets = self.remote_assets()
        self.github.list_assets.side_effect = [
            [remote_assets[0], starter, remote_assets[2]], remote_assets, remote_assets
        ]
        self.github.tag_commit.side_effect = [None, SHA]
        self.github.get_release.return_value = {**self.draft, "draft": False, "immutable": True}
        self.publish()
        self.github.delete_asset.assert_called_once_with(99)
        self.assertEqual(self.github.upload_asset.call_args_list, [call(self.draft, self.assets[1])])
        self.github.finalize.assert_called_once_with(32, make_latest=True)
        self.image.promote.assert_called_once_with()

    def test_retry_after_release_does_not_modify_release_or_regress_aliases(self):
        published = {**self.draft, "draft": False, "immutable": True}
        latest = {**published, "tag_name": "v0.10.0"}
        self.github.list_releases.return_value = [latest, published]
        self.github.get_release.return_value = published
        self.github.tag_commit.return_value = SHA
        self.github.list_assets.return_value = self.remote_assets()
        self.publish()
        self.github.create_draft.assert_not_called()
        self.github.upload_asset.assert_not_called()
        self.github.finalize.assert_not_called()
        self.image.promote.assert_not_called()

    def test_release_must_be_immutable_before_aliases_move(self):
        published = {**self.draft, "draft": False}
        self.github.list_assets.side_effect = [[], self.remote_assets(), self.remote_assets()]
        self.github.get_release.return_value = published
        with self.assertRaisesRegex(release.ReleaseError, "immutable"):
            self.publish()
        self.github.finalize.assert_called_once()
        self.image.promote.assert_not_called()

    def test_tag_pointing_elsewhere_leaves_all_destinations_untouched(self):
        self.github.tag_commit.return_value = "c" * 40
        with self.assertRaisesRegex(release.ReleaseError, "tag"):
            self.publish()
        self.github.create_draft.assert_not_called()
        self.image.stage.assert_not_called()

    def test_rebuilt_artifact_does_not_reuse_an_existing_draft(self):
        self.github.list_releases.return_value = [{**self.draft, "body": "different digest"}]
        with self.assertRaisesRegex(release.ReleaseError, "provenance"):
            self.publish()
        self.github.upload_asset.assert_not_called()
        self.image.stage.assert_not_called()


    def prepare_published_recovery(self):
        published = {**self.draft, "draft": False, "immutable": True, "body": "Edited release notes"}
        self.github.list_releases.return_value = [published]
        self.github.get_release.return_value = published
        self.github.tag_commit.return_value = SHA
        self.github.list_assets.return_value = self.remote_assets()
        self.github.download_asset.return_value = self.manifest

    def test_published_recovery_promotes_only_latest_without_build_artifacts(self):
        self.prepare_published_recovery()
        release.resume_published(self.github, self.image, TAG, SHA)
        self.github.create_draft.assert_not_called()
        self.github.upload_asset.assert_not_called()
        self.github.finalize.assert_not_called()
        self.image.stage.assert_not_called()
        self.image.pull_version_anonymously.assert_called_once_with()
        self.image.promote.assert_called_once_with()

    def test_published_recovery_detects_digest_mismatch_and_keeps_latest(self):
        self.prepare_published_recovery()
        self.image.digest = "sha256:" + "c" * 64
        with self.assertRaisesRegex(release.ReleaseError, release.PROVENANCE_NAME):
            release.resume_published(self.github, self.image, TAG, SHA)
        self.image.promote.assert_not_called()

    def test_published_recovery_verifies_provenance_bytes(self):
        self.prepare_published_recovery()
        self.github.download_asset.return_value = b"unexpected manifest bytes"
        with self.assertRaisesRegex(release.ReleaseError, "different provenance bytes"):
            release.resume_published(self.github, self.image, TAG, SHA)
        self.image.promote.assert_not_called()

    def test_published_recovery_rejects_missing_asset_and_keeps_latest(self):
        self.prepare_published_recovery()
        self.github.list_assets.return_value = self.remote_assets()[:1]
        with self.assertRaisesRegex(release.ReleaseError, "asset"):
            release.resume_published(self.github, self.image, TAG, SHA)
        self.image.promote.assert_not_called()

    def test_published_recovery_respects_a_newer_release(self):
        self.prepare_published_recovery()
        published = self.github.get_release.return_value
        self.github.list_releases.return_value = [{**published, "tag_name": "v0.10.0"}, published]
        release.resume_published(self.github, self.image, TAG, SHA)
        self.image.promote.assert_not_called()


if __name__ == "__main__":
    unittest.main()
