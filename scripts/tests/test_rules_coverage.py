import json
from hashlib import sha256
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest
from zipfile import ZipFile

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import rules_coverage as coverage
from rules_coverage_evidence import migrated_runtime_matches

FIXTURE = Path(__file__).resolve().parents[2] / "contracts/rules/coverage-framework.fixture.json"


class RulesCoverageTests(unittest.TestCase):
    def setUp(self):
        fixture = json.loads(FIXTURE.read_text())
        self.configuration = fixture["configuration"]
        self.proofs = fixture["proofs"]
        self.pack = fixture["pack"]
        self.release = ("test.foundry", "1.1.0")
        self.packs = {self.release: {**self.pack, "sha256": "0" * 64}}
        self.temporary = self.enterContext(tempfile.TemporaryDirectory())
        self.artifacts = Path(self.temporary)
        obligation = self.configuration["obligations"][0]
        ref = list(coverage.exact_references(obligation))[0]
        common = {"schemaVersion": 1, "obligation": obligation["id"], "references": self.proofs[2]["references"],
                  "interactions": [], "archives": self.proofs[2]["archives"]}
        self.proofs[2]["artifact"] = self.artifact("qualification.json", {**common, "kind": "qualification-run",
            "run": {"runner": "cargo-test", "command": ["cargo", "test", "synthetic_variant_qualification"],
                    "stdout": "test synthetic_variant_qualification ... ok", "exitCode": 0}})
        self.proofs[3]["artifact"] = self.artifact("source-review.json", {**common, "kind": "source-review",
            "entries": [{"reference": ref, "digest": coverage.entity_digest(self.pack["entries"][0])}],
            "facts": [{"reference": ref, "id": "variant-present", "pointer": "/data/variant", "observed": True}]})

    def artifact(self, name, value):
        path = self.artifacts / name
        path.write_text(json.dumps(value))
        return {"path": name, "sha256": coverage.digest(path)}

    def audit(self):
        return coverage.audit(self.packs, self.configuration, self.proofs, self.artifacts)

    def test_external_review_keeps_operational_dependencies_and_reopens_stale_context(self):
        old = self.configuration["sourceGaps"]
        archives = {f"{name}@{version}": data["sha256"] for (name, version), data in self.packs.items()}
        rows = [dict(source=row["source"], prior=row, decision=decision, citationGroups=1,
                     reason="Read the cited passage.", remaining="Review the operative dependency.")
                for row, decision in zip(old, ["context-only", "selected-mechanics-dependency"])]
        receipt = dict(schemaVersion=1, kind="external-source-review", archives=archives, sources=rows)
        self.configuration["externalSourceReview"] = self.artifact("external.json", receipt)
        report = self.audit()
        self.assertEqual([row["source"] for row in report["scope"]["sourceGaps"]], [old[1]["source"]])
        self.assertEqual(len(report["scope"]["externalSourceReview"]["sources"]), 2)
        self.assertIsNone(report["scope"]["mechanicalDenominator"])
        self.assertNotIn(old[1]["source"], json.dumps(coverage.public_summary(report)))
        for content in [{**receipt, "archives": {}}, None]:
            if content:
                self.configuration["externalSourceReview"] = self.artifact("external.json", content)
            else:
                (self.artifacts / "external.json").unlink()
            stale = self.audit()["scope"]
            self.assertEqual(stale["sourceGaps"], old)
            self.assertEqual(stale["externalSourceReview"]["status"], "stale")
        self.configuration["externalSourceReview"] = self.artifact("external.json", {**receipt, "sources": rows * 2})
        with self.assertRaisesRegex(ValueError, "duplicate external"):
            self.audit()

    def represented_entity(self, entry_id="fixture.new-1", title="Runario 001"):
        canonical = self.pack["entries"][0]
        obligation = self.configuration["obligations"][0]
        ref = {field: obligation["references"][0][field] for field in ("pack", "version", "entry", "revision")}
        if not self.configuration.get("entityReviews"):
            self.configuration["entityReviews"] = [{**ref, "status": "reviewed", "reason": "Canonical fixture review",
                "digest": coverage.entity_digest(canonical), "obligations": [obligation["id"]]}]
        projection = dict(canonical, id=entry_id, translations={"en": {"name": title, "description": "The same exact mechanism is described here."}}, data={})
        self.pack["entries"].append(projection)
        edge = {"obligation": obligation["id"], "reference": ref, "digest": coverage.entity_digest(canonical),
                "archiveSha256": self.packs[self.release]["sha256"], "obligationDigest": coverage.obligation_digest(obligation)}
        review = {**ref, "entry": entry_id, "digest": coverage.entity_digest(projection), "status": "reviewed",
                  "reason": "Operational source has the same scope as the canonical fixture.", "obligations": [], "representedBy": [edge]}
        artifact = {"schemaVersion": 1, "kind": "represented-source-review", "reference": [review[key] for key in ("pack", "version", "entry", "revision")],
                    "digest": review["digest"], "archiveSha256": self.packs[self.release]["sha256"],
                    "representedBy": [edge], "representationPassages": {"fixture.json#/entries/1": "a" * 64}}
        review["artifact"] = self.artifact("representation.json", artifact)
        self.configuration["entityReviews"].append(review)
        return review, artifact

    def test_representation_reviews_operational_source_without_changing_proof_scope(self):
        prior = self.audit()
        review, _ = self.represented_entity()
        current = self.audit()
        entity = next(row for row in current["entities"] if row["entry"] == review["entry"])
        self.assertEqual(entity["status"], "reviewed")
        self.assertEqual(entity["representedBy"], review["representedBy"])
        self.assertEqual(entity["obligations"], [])
        self.assertEqual(current["proofs"], prior["proofs"])
        self.assertEqual(current["obligations"], prior["obligations"])
        self.assertEqual(current["scope"], prior["scope"])

    def test_representation_fails_when_archive_obligation_receipt_or_canonical_review_drifts(self):
        review, artifact = self.represented_entity()
        select = lambda report: next(row for row in report["entities"] if row["entry"] == review["entry"])
        edge = review["representedBy"][0]
        for field in ("archiveSha256", "digest", "obligationDigest"):
            with self.subTest(field=field):
                saved = edge[field]
                edge[field] = "e" * 64
                review["artifact"] = self.artifact("representation.json", artifact)
                self.assertEqual(select(self.audit())["status"], "stale")
                edge[field] = saved
        review["artifact"] = self.artifact("representation.json", artifact)
        self.assertEqual(select(self.audit())["status"], "reviewed")
        review["artifact"]["sha256"] = "d" * 64
        self.assertEqual(select(self.audit())["status"], "stale")
        review["artifact"] = self.artifact("representation.json", artifact)
        self.configuration["entityReviews"][0]["digest"] = "d" * 64
        self.assertEqual(select(self.audit())["status"], "stale")

    def test_consultative_scope_and_duplicate_representations_are_rejected(self):
        review, artifact = self.represented_entity()
        find = lambda: next(row for row in self.audit()["entities"] if row["entry"] == review["entry"])
        review["status"] = "consultative"
        self.assertEqual(find()["status"], "stale")
        review["status"] = "reviewed"
        review["representedBy"].append(review["representedBy"][0])
        artifact["representedBy"] = review["representedBy"]
        review["artifact"] = self.artifact("representation.json", artifact)
        self.assertEqual(find()["status"], "stale")

    def test_unattested_l4_cannot_promote_an_obligation(self):
        for proof in self.proofs:
            proof.pop("artifact", None)
        report = self.audit()
        self.assertEqual(report["obligations"][0]["level"], "L3")

    def test_proof_registry_revision_must_be_an_integer_at_each_stage(self):
        for proof, previous in zip(self.proofs, ("L1", "L2", "L3", "L3"), strict=True):
            for invalid in (True, 1.0):
                with self.subTest(proof=proof["id"], revision=invalid):
                    proof["references"][0]["revision"] = invalid
                    row = self.audit()["obligations"][0]
                    self.assertEqual((row["level"], row["missingProofs"]), (previous, [proof["id"]]))
                    proof["references"][0]["revision"] = 1

    def test_malformed_obligation_cannot_enter_the_census_as_revision_one(self):
        self.configuration["obligations"][0]["references"][0]["revision"] = True
        with self.assertRaisesRegex(ValueError, "revision"):
            self.audit()

    def test_source_dispositions_bind_typed_revisions_in_both_receipts(self):
        proof = self.proofs[3]
        name = "source-review.json"
        receipt = json.loads((self.artifacts / name).read_bytes())
        receipt["entries"][0]["reference"][-1] = True
        proof["artifact"] = self.artifact(name, receipt)
        self.assertEqual(self.audit()["obligations"][0]["missingProofs"], [proof["id"]])
        review, representation = self.represented_entity()
        representation["reference"][-1] = True
        review["artifact"] = self.artifact("representation.json", representation)
        entity = next(row for row in self.audit()["entities"] if row["entry"] == review["entry"])
        self.assertEqual(entity["status"], "stale")

    def test_receipt_requires_numeric_version_revision_and_process_status(self):
        proof = self.proofs[2]
        name = proof["artifact"]["path"]
        content = (self.artifacts / name).read_bytes()
        for field in ("version", "revision", "exitCode"):
            with self.subTest(field=field):
                artifact = json.loads(content)
                if field == "version":
                    artifact["schemaVersion"] = True
                elif field == "revision":
                    artifact["references"][0]["revision"] = True
                else:
                    artifact["run"]["exitCode"] = False
                proof["artifact"] = self.artifact(name, artifact)
                result = self.audit()["obligations"][0]
                self.assertEqual((result["level"], result["missingProofs"]), ("L3", [proof["id"]]))

    def test_historical_crosswalk_keeps_the_v0510_source_roster(self):
        registry = json.loads(FIXTURE.with_name("coverage.v1.json").read_bytes())
        identifiers = sorted(row["id"] for row in registry["mechanics"])
        self.assertEqual(len(identifiers), 51)
        # Sorted stable IDs from v0.5.10; wording and formatting may evolve.
        self.assertEqual(sha256("\n".join(identifiers).encode()).hexdigest(),
                         "8625795011160560b3981559c87082fc96d4410ff64dc3e47078536f0dd4f72d")

    def test_declared_legacy_rows_cannot_replace_the_legacy_source(self):
        manifest, entry = self.pack["manifest"], self.pack["entries"][0]
        ref = dict(pack=manifest["id"], version=manifest["version"], entry=entry["id"], revision=entry["revision"])
        self.configuration.update(mechanicalDenominatorKnown=True, sourceGaps=[],
                                  sourceReviews=[{"pack": manifest["id"], "version": manifest["version"],
                                                  "sha256": "0" * 64, "status": "reviewed", "reason": "Fixture scope"}],
                                  entityReviews=[{**ref, "digest": coverage.entity_digest(entry), "status": "reviewed",
                                                  "obligations": ["foundry.sentinel"], "reason": "Fixture review"}])
        with self.assertRaisesRegex(ValueError, "denominator"):
            self.audit()

    def test_changed_archive_with_same_entry_revision_invalidates_all_its_proofs(self):
        self.assertEqual(self.audit()["obligations"][0]["level"], "L4")
        self.packs[self.release]["sha256"] = "1" * 64
        result = self.audit()["obligations"][0]
        self.assertEqual(result["level"], "L1")
        self.assertEqual(len(result["missingProofs"]), 4)

    def test_removed_qualification_proof_lowers_level_without_changing_mode(self):
        before = self.audit()
        self.assertEqual(self.audit(), before)
        self.assertEqual(before["obligations"][0]["level"], "L4")
        self.proofs.pop()
        after = self.audit()
        self.assertEqual(after["obligations"][0]["level"], "L3")
        self.assertEqual(after["obligations"][0]["mode"], "interactive")
        self.assertEqual(after["obligations"][0]["missingProofs"], ["sentinel-source-review"])

    def test_damaged_artifact_marks_only_its_own_requirement_obsolete(self):
        for index in (2, 3):
            proof = self.proofs[index]
            with self.subTest(proof=proof["id"]):
                original = proof["artifact"]
                proof["artifact"] = {**original, "sha256": "f" * 64}
                result = self.audit()["obligations"][0]
                self.assertEqual(result["level"], "L3")
                self.assertEqual(result["missingProofs"], [proof["id"]])
                proof["artifact"] = original

        missing_record = self.proofs.pop()
        remaining = self.proofs[-1]
        (self.artifacts / remaining["artifact"]["path"]).unlink()
        result = self.audit()["obligations"][0]
        self.assertEqual(result["missingProofs"], sorted([remaining["id"], missing_record["id"]]))

    def test_evidence_from_an_interacting_obligation_cannot_qualify_this_obligation(self):
        other = dict(self.configuration["obligations"][0], id="foundry.other", interactions=["foundry.sentinel"])
        self.configuration["obligations"][0]["interactions"] = [other["id"]]
        self.configuration["obligations"].append(other)
        report = self.audit()
        by_id = coverage.by_id(report["obligations"])
        self.assertEqual(by_id["foundry.other"]["level"], "L1")
        self.assertEqual(by_id["foundry.sentinel"]["level"], "L3")

    def test_a_qualification_that_requires_a_real_archive_run_cannot_inherit_synthetic_evidence(self):
        case = self.configuration["obligations"][0]
        case["qualification"]["runtimeCases"] = [{"edition": "2024", "slug": "shield", "stat": "armor.class", "bonus": 5, "unit": None}]
        self.assertEqual(self.audit()["obligations"][0]["level"], "L3")

    def test_empty_runtime_scope_cannot_fall_back_to_synthetic_evidence(self):
        obligation = self.configuration["obligations"][0]
        obligation["qualification"]["runtimeCases"] = []
        self.assertEqual(self.audit()["obligations"][0]["level"], "L3")

    def test_source_review_needs_a_fact_for_each_pinned_revision(self):
        obligation = self.configuration["obligations"][0]
        entry = {**self.pack["entries"][0], "id": "rule.test.inlay"}
        self.pack["entries"].append(entry)
        reference = {**obligation["references"][0], "entry": entry["id"]}
        obligation["references"].append(reference)
        obligation["qualification"]["sourceChecks"].append("inlay-present")
        for proof in self.proofs:
            proof["references"].append({key: value for key, value in reference.items() if key != "requiredPaths"})

        run = json.loads((self.artifacts / "qualification.json").read_text())
        run["references"] = self.proofs[2]["references"]
        self.proofs[2]["artifact"] = self.artifact("qualification.json", run)
        review = json.loads((self.artifacts / "source-review.json").read_text())
        review["references"] = self.proofs[3]["references"]
        revision = (reference["pack"], reference["version"], reference["entry"], reference["revision"])
        review["entries"].append({"reference": revision, "digest": coverage.entity_digest(entry)})
        review["facts"].append({**review["facts"][0], "reference": revision, "id": "inlay-present"})
        self.proofs[3]["artifact"] = self.artifact("source-review.json", review)
        self.assertEqual(self.audit()["obligations"][0]["level"], "L4")

        review["facts"][1]["reference"] = review["facts"][0]["reference"]
        self.proofs[3]["artifact"] = self.artifact("source-review.json", review)
        self.assertEqual(self.audit()["obligations"][0]["level"], "L3")

    def test_source_review_rejects_repeated_facts_and_type_mismatches(self):
        path = self.artifacts / "source-review.json"
        review = json.loads(path.read_text())
        fact = review["facts"][0]
        for facts in ([fact, fact], [{**fact, "observed": 1}]):
            with self.subTest(facts=facts):
                self.proofs[3]["artifact"] = self.artifact(path.name, {**review, "facts": facts})
                self.assertEqual(self.audit()["obligations"][0]["level"], "L3")

    def test_migration_receipt_requires_both_evidence_and_exact_archive(self):
        pack, entry = "demo.atelier", "effect.runic-ward"
        legacy = {"packId": pack, "packVersion": "2.0.1", "entryId": entry, "revision": 7}
        declared = {**legacy, "packVersion": "2.4.0", "revision": 9}
        scenario = {"edition": "table", "slug": "ward", "stat": "armor.class", "bonus": 3, "unit": None,
                    "legacy": legacy, "declared": declared}
        original = {f"{pack}@2.0.1": "a" * 64}
        current = {f"{pack}@2.4.0": "b" * 64}
        scope = {"runtimeCases": [scenario], "legacyArchives": original}
        receipt = {"schemaVersion": 1, "runner": "grimoria-effects-http", "binarySha256": "1" * 64,
                   "archives": [{"id": pack, "version": "2.0.1", "sha256": "a" * 64},
                                {"id": pack, "version": "2.4.0", "sha256": "b" * 64}],
                   "cases": [{**scenario, "baseline": 13,
                              **dict.fromkeys(("legacyApplied", "duplicateSuppressed", "survivingSourceVerified", "retry",
                                               "restart", "removed", "otherPlayerDenied"), True)}]}
        refs = {(pack, "2.4.0", entry, 9)}
        artifact = self.artifact("runtime.json", receipt)
        self.assertTrue(migrated_runtime_matches(artifact, scope, current, refs, self.artifacts))
        extra_refs = refs | {(pack, "2.4.0", "effect.second-ward", 1)}
        self.assertFalse(migrated_runtime_matches(artifact, scope, current, extra_refs, self.artifacts))
        self.assertFalse(migrated_runtime_matches(artifact, scope, {f"{pack}@2.4.0": "c" * 64}, refs, self.artifacts))
        receipt["cases"][0]["legacy"] = {**legacy, "revision": 6}
        self.assertFalse(migrated_runtime_matches(self.artifact("runtime.json", receipt), scope, current, refs, self.artifacts))
        receipt["cases"][0]["legacy"] = legacy
        receipt["cases"][0]["removed"] = False
        self.assertFalse(migrated_runtime_matches(self.artifact("runtime.json", receipt), scope, current, refs, self.artifacts))

    def test_qualification_rejects_an_unrelated_run_even_with_a_valid_artifact_digest(self):
        path = self.artifacts / "qualification.json"
        run = json.loads(path.read_text())
        run["run"]["stdout"] = "test other_case ... ok"
        self.proofs[2]["artifact"] = self.artifact(path.name, run)
        self.assertEqual(self.audit()["obligations"][0]["level"], "L3")
        path.write_text("tampered")
        self.assertEqual(self.audit()["obligations"][0]["level"], "L3")

    def test_cast_qualification_requires_the_exact_receipt_and_source_review(self):
        obligation = self.configuration["obligations"][0]
        ref = obligation["references"][0]
        archives = self.proofs[2]["archives"]
        invocation = ["node", "mapping/qa_magic_casts.mjs", "index.json", "--priority"]
        case = {"id": "shared-balance", "result": True, "unauthorizedDenied": True, "debit": 2,
                "references": [{"packId": ref["pack"], "packVersion": ref["version"],
                                "entryId": ref["entry"], "revision": ref["revision"]}]}
        receipt = {"schemaVersion": 1, "runner": "grimoria-magic-casts-http", "index": "index.json",
                   "invocation": invocation, "productRevision": "a" * 40, "binarySha256": "b" * 64,
                   "roles": {"dm": 2, "players": 3}, "restarted": True, "productDirty": False,
                   "stableBinary": True, "sameCommit": True, "failures": [], "cases": [case],
                   "archives": [{"id": ref["pack"], "version": ref["version"], "sha256": archives[f"{ref['pack']}@{ref['version']}"]}]}
        obligation["qualification"]["castRuntime"] = {
            "case": case["id"], "assertions": {"unauthorizedDenied": True, "debit": 2}, "archives": archives,
            **{field: receipt[field] for field in ("productRevision", "binarySha256", "invocation")},
        }
        run = json.loads((self.artifacts / "qualification.json").read_text())
        run["run"] = {"runner": receipt["runner"], "command": invocation, "exitCode": 0}

        def verify(value):
            run["runtime"] = self.artifact("cast-runtime.json", value)
            self.proofs[2]["artifact"] = self.artifact("qualification.json", run)
            return self.audit()["obligations"][0]["level"]

        self.assertEqual(verify(receipt), "L4")
        for altered in (
            {**receipt, "binarySha256": "c" * 64},
            {**receipt, "archives": [{**receipt["archives"][0], "sha256": "3" * 64}]},
            {**receipt, "cases": [{**case, "debit": True}]},
            {**receipt, "cases": [{**case, "references": [{**case["references"][0], "revision": ref["revision"] + 1}]}]},
            {**receipt, "cases": [{**case, "references": [{**case["references"][0], "revision": True}]}]},
            {**receipt, "failures": [{"id": case["id"], "message": "failed"}]},
            {**receipt, "restarted": False},
        ):
            self.assertEqual(verify(altered), "L3")
        cast_runtime = obligation["qualification"]["castRuntime"]
        assertions = cast_runtime["assertions"]
        cast_runtime["assertions"] = {"id": case["id"], "result": True, "references": case["references"]}
        self.assertEqual(verify(receipt), "L3")
        cast_runtime["assertions"] = assertions
        verify(receipt)
        self.proofs[2]["artifact"] = self.artifact("qualification.json", {key: value for key, value in run.items() if key != "runtime"})
        self.assertEqual(self.audit()["obligations"][0]["level"], "L3")
        verify(receipt)
        self.proofs.pop()
        self.assertEqual(self.audit()["obligations"][0]["level"], "L3")

    def test_consultative_disposition_requires_attestation_for_a_screened_entity(self):
        entry = self.pack["entries"][0]
        entry["data"] = {"rules": {"trigger": "drumbeat"}}
        ref = (self.release[0], self.release[1], entry["id"], entry["revision"])
        fingerprint = coverage.entity_digest(entry)
        self.configuration["obligations"] = []
        review = dict(zip(("pack", "version", "entry", "revision"), ref), digest=fingerprint,
                      status="consultative", obligations=[], reason="Fixture consultation")
        self.configuration["entityReviews"] = [review]
        self.assertEqual(self.audit()["entities"][0]["status"], "stale")
        review["artifact"] = self.artifact("consultative.json", {"schemaVersion": 1, "kind": "consultative-review",
            "reference": ref, "digest": fingerprint, "disposition": "non-operational", "screenedFamilies": ["activation"]})
        self.assertEqual(self.audit()["entities"][0]["status"], "consultative")

    def test_unsignalled_consultative_entry_verifies_its_supplied_receipt(self):
        entry = self.pack["entries"][0]
        entry["data"] = {}
        entry["translations"]["en"]["description"] = "Atelier illustrations."
        self.configuration["obligations"] = []
        reference = [*self.release, entry["id"], entry["revision"]]
        review = dict(zip(("pack", "version", "entry", "revision"), reference),
                      status="consultative", reason="Atelier illustrations.", obligations=[],
                      digest=coverage.entity_digest(entry))
        self.configuration["entityReviews"] = [review]
        receipt = {"schemaVersion": 1, "kind": "consultative-review", "reference": reference,
                   "digest": review["digest"], "disposition": "non-operational", "screenedFamilies": []}
        review["artifact"] = self.artifact("consultation.json", receipt)
        verified = self.audit()["entities"][0]
        self.assertEqual(verified["families"], {})
        self.assertEqual(verified["status"], "consultative")

        for change in ({"schemaVersion": True}, {"reference": [*reference[:-1], True]},
                       {"screenedFamilies": None}, {"screenedFamilies": ["activation"]},
                       {"digest": "9" * 64}):
            with self.subTest(change=change):
                review["artifact"] = self.artifact("consultation.json", receipt | change)
                self.assertEqual(self.audit()["entities"][0]["status"], "stale")
        (self.artifacts / "consultation.json").unlink()
        self.assertEqual(self.audit()["entities"][0]["status"], "stale")

        self.configuration.update(
            mechanicalDenominatorKnown=True, sourceGaps=[],
            sourceReviews=[{"pack": self.release[0], "version": self.release[1], "sha256": "0" * 64,
                            "status": "reviewed", "reason": "Complete synthetic scope"}],
            legacyInventory=self.artifact("legacy.json", {"mechanics": []}),
        )
        del review["artifact"]
        with self.assertRaisesRegex(ValueError, "denominator"):
            self.audit()
        review["artifact"] = self.artifact("consultation.json", receipt)
        self.assertEqual(self.audit()["scope"]["mechanicalDenominator"], 0)

    def test_new_source_revision_does_not_inherit_the_previous_evidence(self):
        self.configuration["obligations"][0]["references"][0]["revision"] = 2
        self.pack["entries"][0]["revision"] = 2
        report = self.audit()
        self.assertEqual(report["obligations"][0]["level"], "L1")
        self.assertEqual(len(report["obligations"][0]["missingProofs"]), 4)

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

    def test_dashboard_render_command_preserves_order_and_script_safe_json(self):
        snapshots = [
            {"z": "</sCrIpT><img src=x>{{REGISTRY}}", "label": "Corrente フェイ 🔑", "number": -0.0},
            {"nested": [{"b": 1.0, "a": None}, "prima\nseconda"], "label": "Precedente I II"},
            {"label": "Storico", "summary": "\\"},
        ]
        paths = []
        for index, report in enumerate(snapshots):
            paths.append(self.artifacts / f"snapshot-{index}.json")
            paths[-1].write_text(json.dumps(report, ensure_ascii=False, indent=4), encoding="utf-8")
        output = self.artifacts / "dashboard.html"
        subprocess.run(
            [sys.executable, "-B", coverage.__file__, "--dashboard", str(output),
             "--render-report", str(paths[0]), "--history", str(paths[1]), "--history", str(paths[2])],
            check=True,
        )
        html = output.read_text(encoding="utf-8")
        payload = re.search(r'<script type="application/json" id="reports">(.*?)</script>', html, re.DOTALL)[1]
        expected = json.dumps(snapshots, ensure_ascii=False, sort_keys=True, separators=(",", ":"), allow_nan=False)
        self.assertEqual(payload, expected.replace("<", "\\u003c"))
        self.assertEqual(json.loads(payload), snapshots)
        self.assertEqual(html, coverage.dashboard(snapshots[0], snapshots[1:]))

    def test_failed_streams_leave_existing_output_and_no_temporary_file(self):
        output = self.artifacts / "existing"
        output.write_bytes(b"previous")
        files = set(self.artifacts.iterdir())
        with self.assertRaises(ValueError):
            coverage.write_dashboard(output, iter([{"ok": "</script>"}, {"float": float("nan")}]))
        with self.assertRaises(ValueError):
            coverage.write_json(output, {"ok": [1] * 20000, "z": float("nan")})
        self.assertEqual(output.read_bytes(), b"previous")
        self.assertEqual(set(self.artifacts.iterdir()), files)

    def test_streamed_json_preserves_pretty_serialization(self):
        output = self.artifacts / "report.json"
        report = {"z": ["<" * 2300, "🤖\n"] * 20, "audit": self.audit()}
        coverage.write_json(output, report)
        self.assertEqual(output.read_bytes(), coverage.json_text(report).encode("utf-8"))

    def test_denominator_requires_every_entity_and_becomes_stale_after_a_new_entry_or_trigger(self):
        manifest, entry = self.pack["manifest"], self.pack["entries"][0]
        ref = dict(pack=manifest["id"], version=manifest["version"], entry=entry["id"], revision=entry["revision"])
        self.configuration.update(mechanicalDenominatorKnown=True, sourceGaps=[],
                                  sourceReviews=[{"pack": manifest["id"], "version": manifest["version"],
                                                  "sha256": "0" * 64, "status": "reviewed", "reason": "Fixture scope"}],
                                  entityReviews=[{**ref, "digest": coverage.entity_digest(entry), "status": "reviewed",
                                                  "obligations": ["foundry.sentinel"], "reason": "Fixture review"}])
        self.configuration["legacyInventory"] = self.artifact("legacy.json", {"mechanics": []})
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

    def test_parity_projection_counts_only_applicable_l4_and_hashes_the_sorted_lock(self):
        report = self.audit()
        original_pack = report["packs"][0]
        earlier_pack = {**original_pack, "id": "test.annex", "sha256": "1" * 64}
        report["packs"].append(earlier_pack)
        expected = [{
            "id": row["id"], "version": row["version"], "sha256": row["sha256"],
        } for row in (earlier_pack, original_pack)]
        lock_bytes = (json.dumps(expected, ensure_ascii=False, indent=2, sort_keys=True) + "\n").encode("utf-8")
        legacy = coverage.public_summary(report)
        self.assertNotIn("lockSha256", legacy)
        self.assertNotIn("eligibleL4", legacy["scope"])
        parity = coverage.public_summary(report, parity=True)
        self.assertEqual(parity["scope"]["eligibleL4"], 1)
        self.assertEqual(parity["lockSha256"], sha256(lock_bytes).hexdigest())

        report["obligations"][0]["mode"] = "not-applicable"
        parity = coverage.public_summary(report, parity=True)
        self.assertEqual(parity["levels"]["L4"], 1)
        self.assertEqual(parity["scope"]["eligibleL4"], 0)

    def test_parity_exposes_only_reconciled_historical_counts(self):
        report = self.audit()
        counts = {"total": 3, "complete": 1, "partial": 1, "pending": 1}
        report["historicalReviewProgress"] = {**counts, "internalSources": ["private"]}
        self.assertNotIn("historicalReviewProgress", coverage.public_summary(report))
        self.assertEqual(coverage.public_summary(report, parity=True)["historicalReviewProgress"], counts)
        for wrong in (True, -1, 0):
            with self.subTest(wrong=wrong), self.assertRaises(ValueError):
                report["historicalReviewProgress"]["pending"] = wrong
                coverage.public_summary(report, parity=True)

    def test_structured_data_is_a_separate_gate(self):
        self.pack["entries"][0]["data"] = {}
        report = self.audit()
        self.assertEqual(report["obligations"][0]["level"], "L0")
        self.assertEqual(report["obligations"][0]["mode"], "interactive")
