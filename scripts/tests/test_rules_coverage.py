import json
from pathlib import Path
import sys
import tempfile
import unittest
from zipfile import ZipFile

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import rules_coverage as coverage

FIXTURE = Path(__file__).resolve().parents[2] / "contracts/rules/coverage-framework.fixture.json"


class RulesCoverageTests(unittest.TestCase):
    def setUp(self):
        fixture = json.loads(FIXTURE.read_text())
        self.configuration = fixture["configuration"]
        self.proofs = fixture["proofs"]
        self.pack = fixture["pack"]
        self.release = ("test.foundry", "1.1.0")
        self.packs = {self.release: {**self.pack, "sha256": "0" * 64}}

    def audit(self):
        return coverage.audit(self.packs, self.configuration, self.proofs)

    def test_removed_qualification_proof_lowers_level_without_changing_mode(self):
        before = self.audit()
        self.assertEqual(self.audit(), before)
        self.assertEqual(before["obligations"][0]["level"], "L4")
        self.proofs.pop()
        after = self.audit()
        self.assertEqual(after["obligations"][0]["level"], "L3")
        self.assertEqual(after["obligations"][0]["mode"], "interactive")
        self.assertEqual(after["obligations"][0]["missingProofs"], ["sentinel-qualification"])

    def test_evidence_from_an_interacting_obligation_cannot_qualify_this_obligation(self):
        other = dict(self.configuration["obligations"][0], id="foundry.other", interactions=["foundry.sentinel"])
        self.configuration["obligations"][0]["interactions"] = [other["id"]]
        self.configuration["obligations"].append(other)
        report = self.audit()
        by_id = coverage.by_id(report["obligations"])
        self.assertEqual(by_id["foundry.other"]["level"], "L1")
        self.assertEqual(by_id["foundry.sentinel"]["level"], "L4")

    def test_new_source_revision_does_not_inherit_the_previous_evidence(self):
        self.configuration["obligations"][0]["references"][0]["revision"] = 2
        self.pack["entries"][0]["revision"] = 2
        report = self.audit()
        self.assertEqual(report["obligations"][0]["level"], "L1")
        self.assertEqual(len(report["obligations"][0]["missingProofs"]), 3)

    def test_archive_digest_and_exact_revision_are_checked(self):
        with tempfile.TemporaryDirectory() as name:
            folder = Path(name)
            archive, index = folder / "pack.zip", folder / "index.json"
            with ZipFile(archive, "w") as out:
                for key, value in self.pack.items():
                    out.writestr(f"{key}.json", json.dumps(value))
            record = {"test.foundry": {"version": "1.1.0", "path": archive.name,
                                       "sha256": coverage.digest(archive), "dependencies": [],
                                       "counts": {"entries": 1}}}
            index.write_text(json.dumps(record))
            self.assertEqual(set(coverage.load_packs(folder, [index])), {self.release})
            record["test.foundry"]["sha256"] = "0" * 64
            index.write_text(json.dumps(record))
            with self.assertRaisesRegex(ValueError, "digest"):
                coverage.load_packs(folder, [index])
        self.configuration["obligations"][0]["references"][0]["revision"] = 2
        with self.assertRaisesRegex(ValueError, "revision"):
            self.audit()

    def test_public_projection_and_dashboard_keep_private_data_in_the_right_output(self):
        private = self.audit()
        public = json.dumps(coverage.public_summary(private))
        self.assertEqual(private["scope"]["mechanicalDenominator"], None)
        self.assertEqual(private["scope"]["censusedObligations"], 1)
        for marker in ("test.foundry", "rule.test.sentinel", "SENTINEL SECRET", "sentinel-qualification"):
            self.assertNotIn(marker, public)
        self.assertIn('"mechanicalDenominator": null', public)
        self.assertIn('"uncensused": 1', public)
        self.assertIn('"unverified": 1', public)
        self.assertIn('"L4": 1', public)
        self.configuration["obligations"][0]["title"] = "</script><img src=x>"
        html = coverage.dashboard(self.audit(), [private])
        self.assertIn("\\u003c/script", html)
        self.assertIn("SENTINEL SECRET", html)
        self.assertIn('id="search"', html)

    def test_denominator_requires_every_entity_and_becomes_stale_after_a_new_entry_or_trigger(self):
        manifest, entry = self.pack["manifest"], self.pack["entries"][0]
        ref = dict(pack=manifest["id"], version=manifest["version"], entry=entry["id"], revision=entry["revision"])
        self.configuration.update(mechanicalDenominatorKnown=True, sourceGaps=[],
                                  sourceReviews=[{"pack": manifest["id"], "version": manifest["version"],
                                                  "sha256": "0" * 64, "status": "reviewed", "reason": "Fixture scope"}],
                                  entityReviews=[{**ref, "digest": coverage.entity_digest(entry), "status": "reviewed",
                                                  "obligations": ["foundry.sentinel"], "reason": "Fixture review"}])
        self.assertEqual(self.audit()["scope"]["mechanicalDenominator"], 1)
        other = dict(entry, id="rule.test.new-variant")
        self.pack["entries"].append(other)
        with self.assertRaisesRegex(ValueError, "denominator"):
            self.audit()
        self.pack["entries"].pop()
        entry["data"]["rules"] = {"trigger": "on-drumbeat", "contributions": [{"operation": "new-gain"}]}
        with self.assertRaisesRegex(ValueError, "denominator"):
            self.audit()
        self.configuration["mechanicalDenominatorKnown"] = False
        entity = self.audit()["entities"][0]
        self.assertEqual(entity["status"], "stale")
        self.assertEqual(entity["declaredShapes"], ["operation.new-gain", "trigger.on-drumbeat"])

    def test_not_applicable_has_reason_and_stays_outside_eligible_denominator(self):
        obligation = self.configuration["obligations"][0]
        obligation["mode"] = "not-applicable"
        with self.assertRaisesRegex(ValueError, "reason"):
            self.audit()
        obligation["reason"] = "Synthetic operation outside the current rules domain"
        report = self.audit()
        self.assertEqual(report["scope"]["eligibleCensusedObligations"], 0)
        self.assertEqual(report["obligations"][0]["level"], "L4")

    def test_structured_data_is_a_separate_gate(self):
        self.pack["entries"][0]["data"] = {}
        report = self.audit()
        self.assertEqual(report["obligations"][0]["level"], "L0")
        self.assertEqual(report["obligations"][0]["mode"], "interactive")
