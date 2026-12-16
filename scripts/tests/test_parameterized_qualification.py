import json
from copy import deepcopy
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import rules_coverage as coverage


FIXTURE = Path(__file__).resolve().parents[2] / "contracts/rules/coverage-framework.fixture.json"


class ParameterizedQualificationTests(unittest.TestCase):
    def setUp(self):
        fixture = json.loads(FIXTURE.read_text())
        self.configuration = fixture["configuration"]
        self.obligation = self.configuration["obligations"][0]
        self.proofs = fixture["proofs"]
        self.pack = fixture["pack"]
        self.pack["entries"][0]["data"]["capacity"] = 5
        self.packs = {("test.foundry", "1.1.0"): {**self.pack, "sha256": "0" * 64}}
        self.root = Path(self.enterContext(TemporaryDirectory()))
        self.archive = self.proofs[2]["archives"]
        self.reference = self.proofs[2]["references"][0]
        self.common = {
            "schemaVersion": 1,
            "obligation": self.obligation["id"],
            "references": [self.reference],
            "interactions": [],
            "archives": self.archive,
        }
        self.lock = {"test.foundry": {"version": "1.1.0", "sha256": "0" * 64}}
        self.lock_file = self.artifact("lock.json", self.lock)
        self.build = {"lockSha256": self.lock_file["sha256"], "commit": "1" * 40, "tree": "2" * 40,
                      "binaries": {"grimoria-server": "3" * 64}}
        self.command = ["node", "synthetic-runner.mjs", "--output", "trace.json"]
        self.case = {
            "id": "capacity",
            "references": [self.reference],
            "parameters": [{"id": "capacity", "reference": self.reference, "pointer": "/data/capacity", "value": 5}],
            "captures": [
                {"id": "before", "role": "player", "method": "GET", "path": "/api/players/{id}/uses", "status": 200},
                {"id": "other", "role": "visitor", "method": "POST", "path": "/api/players/{id}/uses", "status": 404},
                {"id": "denial-state", "role": "player", "method": "GET", "path": "/api/players/{id}/uses", "status": 200},
                {"id": "commit", "role": "player", "method": "POST", "path": "/api/players/{id}/uses", "status": 200},
                {"id": "after", "role": "player", "method": "GET", "path": "/api/players/{id}/uses", "status": 200},
            ],
            "checks": [
                {"id": "capacity", "kind": "parameter", "capture": "before", "pointer": "/response/body/capacity", "parameter": "capacity"},
                {"id": "unchanged", "kind": "unchanged", "before": "before", "operation": "other", "after": "denial-state", "pointer": "/response/body/current", "from": 2, "to": 2},
                {"id": "spent", "kind": "change", "before": "denial-state", "operation": "commit", "after": "after", "pointer": "/response/body/current", "from": 2, "to": 1},
            ],
            "requires": ["negative", "permission", "change", "unchanged"],
            "interactionChecks": {},
        }
        before = {"current": 2, "capacity": 5}
        payloads = [before, {"error": "Not found"}, before, {"revision": 9}, {"current": 1, "capacity": 5}]
        self.trace = {"schemaVersion": 1, "case": self.case["id"], "frames": [
            {"id": expected["id"], "actor": {"kind": expected["role"], "identity": expected["role"] + "-identity"},
             "request": {"method": expected["method"], "path": "/api/players/alfa/uses", "body": {"amount": 1} if expected["method"] == "POST" else None},
             "response": {"status": expected["status"], "body": response}}
            for expected, response in zip(self.case["captures"], payloads, strict=True)
        ]}
        self.obligation["qualification"] = {"sourceChecks": ["capacity"], "parameterizedRuntime": {
            "command": self.command, "productRevision": self.build["commit"], "binarySha256": "3" * 64,
            "lockSha256": self.lock_file["sha256"], "cases": [self.case], "executionArchives": self.archive,
        }}
        reference = [self.reference[field] for field in ("pack", "version", "entry", "revision")]
        self.proofs[3]["artifact"] = self.artifact("source-review.json", {
            **self.common, "kind": "source-review",
            "entries": [{"reference": reference, "digest": coverage.entity_digest(self.pack["entries"][0])}],
            "facts": [{"reference": reference, "id": "capacity", "pointer": "/data/capacity", "observed": 5}],
        })

    def artifact(self, name, data):
        path = self.root / name
        path.write_text(json.dumps(data), encoding="utf-8")
        return {"path": name, "sha256": coverage.digest(path)}

    def result(self, edit_runtime=None):
        runtime = {"schemaVersion": 1, "runner": "grimoria-http-qualification", "command": self.command[:], "exitCode": 0,
                   "productRevision": self.build["commit"], "binarySha256": self.build["binaries"]["grimoria-server"],
                   "lockIndex": self.lock_file, "buildProvenance": self.artifact("build.json", self.build), "executionArchives": self.archive,
                   "cases": [{"id": "capacity", "references": [deepcopy(self.reference)], "trace": self.artifact("trace.json", self.trace)}]}
        if edit_runtime:
            edit_runtime(runtime)
        self.proofs[2]["artifact"] = self.artifact("qualification.json", {**self.common, "kind": "qualification-run",
            "runtime": self.artifact("runtime.json", runtime)})
        report = coverage.audit(self.packs, self.configuration, self.proofs, self.root)
        return next(row for row in report["obligations"] if row["id"] == self.obligation["id"])

    def test_exact_pins_observed_change_denial_and_source_earn_l4(self):
        self.assertEqual(self.result()["level"], "L4")
        self.proofs[3].pop("artifact")
        self.assertEqual(self.result()["level"], "L3")

    def test_local_report_cannot_add_claims_in_place_of_captures(self):
        self.trace["frames"][4]["response"]["body"] = {"current": 2, "capacity": 5}
        self.trace["assertions"] = {"current": 1}
        self.assertEqual(self.result()["level"], "L3")
        del self.trace["assertions"]
        self.assertEqual(self.result()["level"], "L3")

    def test_case_missing_or_empty_or_duplicate_blocks_qualification(self):
        self.assertEqual(self.result(lambda run: run["cases"].clear())["level"], "L3")
        self.assertEqual(self.result(lambda run: run["cases"].append(run["cases"][0]))["level"], "L3")
        self.trace["frames"].clear()
        self.assertEqual(self.result()["level"], "L3")

    def test_scope_and_lock_drift_block_qualification_even_for_another_pack(self):
        self.assertEqual(self.result(lambda run: run.update(command=["node", "different.mjs"]))["level"], "L3")
        self.assertEqual(self.result(lambda run: run.update(binarySha256="4" * 64))["level"], "L3")
        self.packs[("test.extra", "1.0.0")] = {"manifest": {"id": "test.extra", "version": "1.0.0", "name": "Extra", "dependencies": []}, "entries": [], "sha256": "4" * 64}
        self.assertEqual(self.result()["level"], "L3")

    def test_execution_sublock_must_include_exact_sources_and_dependencies(self):
        self.assertEqual(self.result(lambda run: run.update(executionArchives={}))["level"], "L3")
        self.assertEqual(self.result(lambda run: run.update(executionArchives={"test.foundry@1.1.0": "a" * 64}))["level"], "L3")
        self.lock["test.foundry"]["dependencies"] = [{"id": "test.addendum", "version": "1.0.0"}]
        self.lock_file = self.artifact("lock.json", self.lock)
        self.build["lockSha256"] = self.lock_file["sha256"]
        self.obligation["qualification"]["parameterizedRuntime"]["lockSha256"] = self.lock_file["sha256"]
        self.assertEqual(self.result()["level"], "L3")

    def test_source_data_and_runtime_actor_roles_are_independently_bound(self):
        self.case["parameters"][0]["value"] = 4
        self.assertEqual(self.result()["level"], "L3")
        self.case["parameters"][0]["value"] = 5
        self.trace["frames"][1]["actor"]["identity"] = self.trace["frames"][0]["actor"]["identity"]
        self.assertEqual(self.result()["level"], "L3")

    def test_role_can_have_multiple_real_accounts_without_swapping_reads(self):
        self.case["captures"].append({**self.case["captures"][-1], "id": "second-player"})
        other_player = deepcopy(self.trace["frames"][-1])
        other_player.update(id="second-player", actor={"kind": "player", "identity": "second-player"})
        self.trace["frames"].append(other_player)
        self.assertEqual(self.result()["level"], "L4")
        self.trace["frames"][4]["actor"]["identity"] = "second-player"
        self.assertEqual(self.result()["level"], "L3")

    def test_denial_applies_to_the_same_operation_and_resource(self):
        self.trace["frames"][1]["request"]["path"] = "/api/players/beta/uses"
        self.assertEqual(self.result()["level"], "L3")
        self.trace["frames"][1]["request"]["path"] = "/api/players/alfa/uses"
        self.trace["frames"][2]["response"]["body"] = {"current": 1, "capacity": 5}
        self.assertEqual(self.result()["level"], "L3")

    def test_lookup_query_is_bound_to_the_raw_request_and_permission_evidence(self):
        query = {"releaseId": "{id}", "revision": "1", "physicalTotal": "5"}
        actual = {**query, "releaseId": "candidate-release-3"}
        for capture in self.case["captures"]:
            capture["query"] = query
        for capture in self.trace["frames"]:
            capture["request"]["query"] = actual.copy()
        self.assertEqual(self.result()["level"], "L4")
        self.trace["frames"][1]["request"]["query"]["physicalTotal"] = "4"
        self.assertEqual(self.result()["level"], "L3")
        self.trace["frames"][1]["request"]["query"] = actual.copy()
        self.case["captures"][1]["query"] = None
        self.assertEqual(self.result()["level"], "L3")

    def test_absence_reads_the_successful_response_collection(self):
        self.case["checks"].append({"id": "no-choice", "kind": "absent", "capture": "after",
                                    "pointer": "/response/body/choices", "value": "feature.foundry.recharge"})
        self.trace["frames"][4]["response"]["body"]["choices"] = [{"entry": "feature.another"}]
        self.assertEqual(self.result()["level"], "L4")
        self.trace["frames"][4]["response"]["body"]["choices"].append({"entry": "feature.foundry.recharge"})
        self.assertEqual(self.result()["level"], "L3")
        self.trace["frames"][4]["response"]["body"]["choices"] = None
        self.assertEqual(self.result()["level"], "L3")

    def test_interaction_requires_an_actual_check_and_an_exact_reference(self):
        self.obligation["interactions"] = ["foundry.interaction"]
        self.configuration["obligations"].append({**self.obligation, "id": "foundry.interaction", "interactions": [], "requirements": {}})
        self.common["interactions"] = ["foundry.interaction"]
        source = json.loads((self.root / "source-review.json").read_text())
        source["interactions"] = self.common["interactions"]
        self.proofs[3]["artifact"] = self.artifact("source-review.json", source)
        self.assertEqual(self.result()["level"], "L3")
        self.case["interactionChecks"] = {"foundry.interaction": ["absent"]}
        self.assertEqual(self.result()["level"], "L3")
        self.case["interactionChecks"] = {"foundry.interaction": ["spent"]}
        self.assertEqual(self.result()["level"], "L4")
        self.assertEqual(self.result(lambda run: run["cases"][0]["references"][0].update(revision=99))["level"], "L3")
