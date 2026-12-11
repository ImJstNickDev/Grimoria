import hashlib
import json
import unittest
from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path
from unittest.mock import patch

from scripts.release_gate import PARITY_AGGREGATE, GateError, GitHub, read_candidate_coverage, select_candidate

REPO = "ImJstNickDev/Grimoria"
FIRST = "a" * 40
LAST = "b" * 40
LATER = "c" * 40
OTHER = "d" * 40
HEAD = "e" * 40
PARITY_TAG = "v0.5.11"
LOCK = "1" * 64
AUDIT = "2" * 64
BINARY = "3" * 64
EVIDENCE = "4" * 64
CREATED = "2026-10-01T10:00:00Z"
MERGED = "2026-10-01T12:00:00Z"


def parity_aggregate():
    return {
        "schemaVersion": 1,
        "lockSha256": LOCK,
        "scope": {"mechanicalDenominator": 3, "eligibleCensusedObligations": 3, "censusedObligations": 4,
                  "eligibleL4": 3, "uncensused": 0, "unverified": 0},
        "inventory": {"packs": 14, "releases": 14, "entries": 6000},
        "entityReviews": {"reviewed": 5746, "consultative": 254, "unreviewed": 0, "stale": 0},
        "historicalReviewProgress": {"total": 5746, "complete": 5746, "partial": 0, "pending": 0},
        "legacyRegister": {"reviewed": 41, "out-of-scope": 10, "partly-linked": 0, "unreconciled": 0},
        "historicalRegisterReconciliation": {
            "total": 51, "reconciled": 41, "excluded": 10, "atoms": 55,
            "resolutions": {"mapped": 43, "workflow": 12}, "linkedQualifiedObligations": 2,
        },
        "modes": {"automatic": 1, "interactive": 1, "assisted": 1, "manual-uncovered": 0, "not-applicable": 1},
        "levels": {"L0": 1, "L1": 0, "L2": 0, "L3": 0, "L4": 3},
        "missingProofObligations": 0,
        "backlog": dict.fromkeys(("dependency", "integration", "legacyUnreconciled", "platform", "qualification", "regression"), 0)
        | {"content": dict.fromkeys(("acquisition", "activation", "conditions", "durations",
                                     "modifiers", "movement", "resources", "rolls"), 0)},
    }


def parity_attestation(payload):
    return {
        "schemaVersion": 1, "tag": PARITY_TAG, "candidateSha": LAST,
        "aggregateSha256": hashlib.sha256(payload).hexdigest(),
        "lockSha256": LOCK,
        "qualification": {"candidateSha": LAST, "lockSha256": LOCK,
                          "binarySha256": BINARY, "evidenceSha256": EVIDENCE},
        "audit": {"candidateSha": LAST, "lockSha256": LOCK, "evidenceSha256": EVIDENCE,
                  "reportSha256": AUDIT, "replaySha256": AUDIT},
    }


def issue(number, sha):
    return {
        "number": number,
        "state": "CLOSED",
        "stateReason": "COMPLETED",
        "timelineItems": {
            "nodes": [
                {
                    "__typename": "ClosedEvent",
                    "createdAt": "2026-10-01T12:00:01Z",
                    "closer": {
                        "__typename": "PullRequest",
                        "number": 100 + number,
                        "merged": True,
                        "createdAt": CREATED,
                        "mergedAt": MERGED,
                        "repository": {"nameWithOwner": REPO},
                        "baseRefName": "main",
                        "headRefName": f"work-{number}",
                        "headRepository": {"nameWithOwner": REPO},
                        "headRefOid": f"{number:x}" * 40,
                        "mergeCommit": {"oid": sha},
                    },
                }
            ]
        },
    }


def run(id, event, branch, sha, conclusion="success", pulls=None):
    return {
        "id": id,
        "run_attempt": 1,
        "event": event,
        "head_branch": branch,
        "head_sha": sha,
        "head_repository": {"full_name": REPO},
        "status": "completed",
        "conclusion": conclusion,
        "created_at": "2026-10-01T11:00:00Z",
        "pull_requests": pulls if pulls is not None else [],
    }


class FakeGitHub:
    repo = REPO

    def __init__(self):
        self.versions = [self.milestone(1, "v0.1", 2)]
        self.members = {1: [issue(1, FIRST), issue(2, LAST)]}
        self.tags = {}
        self.releases = {}
        self.runs = {
            ("pr-contract.yml", "pull_request", "1" * 40): [
                run(11, "pull_request", "work-1", "1" * 40)
            ],
            ("pr-contract.yml", "pull_request", "2" * 40): [
                run(12, "pull_request", "work-2", "2" * 40)
            ],
            ("ci.yml", "push", LAST): [run(13, "push", "main", LAST)],
        }
        self.jobs = {
            11: [self.job("Contratto PR", "1" * 40)],
            12: [self.job("Contratto PR", "2" * 40)],
            13: [self.job("Fondamenta", LAST)],
        }

    @staticmethod
    def milestone(number, title, closed, opened=0):
        return {
            "number": number,
            "title": title,
            "open": {"totalCount": opened},
            "closed": {"totalCount": closed},
        }

    @staticmethod
    def job(name, sha, conclusion="success"):
        return {
            "name": name,
            "head_sha": sha,
            "status": "completed",
            "conclusion": conclusion,
        }

    def milestones(self):
        return self.versions

    def issues(self, number):
        return self.members[number]

    def published_release(self, tag):
        return self.releases.get(tag)

    def list_releases(self):
        return self.releases.values()

    def provenance(self, release):
        return release["provenance"]

    def tag_commit(self, tag):
        return self.tags.get(tag)

    def workflow_runs(self, workflow, event, sha):
        return self.runs.get((workflow, event, sha), [])

    def workflow_jobs(self, run_id, attempt):
        return self.jobs.get(run_id, [])


class ReleaseGateTests(unittest.TestCase):
    def setUp(self):
        self.github = FakeGitHub()
        self.history = [LATER, LAST, FIRST]

    def select(self, **kwargs):
        with redirect_stdout(StringIO()):
            return select_candidate(self.github, self.history, **kwargs)

    def publish_previous(self, tag, sha):
        self.github.tags[tag] = sha
        self.github.releases[tag] = {
            "draft": False,
            "prerelease": False,
            "immutable": True,
            "tag_name": tag,
            "provenance": {"revision": sha, "version": tag[1:]},
        }

    def test_selects_final_integrated_issue_not_newer_main_head(self):
        result = self.select()
        self.assertEqual(
            (result.tag, result.sha, result.version), ("v0.1.0", LAST, "0.1.0")
        )
        self.assertEqual(result.ci_run, 13)
        self.assertEqual(result.pr_runs, ((101, 11), (102, 12)))
        self.github.members[1].reverse()
        self.history.insert(0, HEAD)
        self.assertEqual(self.select(), result)

    def test_v0511_requires_coverage_in_exact_candidate_even_for_resume(self):
        self.github.versions[0]["title"] = PARITY_TAG
        with self.assertRaisesRegex(GateError, "Manca l’attestazione"):
            self.select()
        payload = json.dumps(parity_aggregate()).encode()
        approval = json.dumps(parity_attestation(payload))
        with patch("scripts.release_gate.read_candidate_coverage", return_value=payload) as reader:
            candidate = self.select(parity_attestation=approval)
            self.assertEqual(candidate.sha, LAST)
            reader.assert_called_once_with(LAST)
            revalidated = self.select(expected_tag=PARITY_TAG, expected_sha=LAST, parity_attestation=approval)
            self.assertEqual(revalidated, candidate)
        self.publish_previous(PARITY_TAG, LAST)
        with self.assertRaisesRegex(GateError, "Manca l’attestazione"):
            self.select(resume_tag=PARITY_TAG)
        with patch("scripts.release_gate.read_candidate_coverage", return_value=payload):
            self.assertTrue(self.select(resume_tag=PARITY_TAG, parity_attestation=approval).published)

    def test_exact_v0511_candidate_blob_is_read_from_git(self):
        with patch("scripts.release_gate.subprocess.check_output", return_value=b"aggregate") as command:
            self.assertEqual(read_candidate_coverage(LAST), b"aggregate")
            self.assertEqual(command.call_args.args[0], ["git", "show", f"{LAST}:{PARITY_AGGREGATE}"])

    def test_v0511_rejects_the_z8_public_aggregate(self):
        self.github.versions[0]["title"] = PARITY_TAG
        payload = (Path(__file__).resolve().parents[2] / "contracts/rules/coverage-v0510.aggregate.json").read_bytes()
        with patch("scripts.release_gate.read_candidate_coverage", return_value=payload):
            with self.assertRaisesRegex(GateError, "denominatore meccanico verificato"):
                self.select(parity_attestation=json.dumps(parity_attestation(payload)))

    def test_v0511_rejects_incomplete_aggregate_even_with_matching_digest(self):
        self.github.versions[0]["title"] = PARITY_TAG
        for section, key, value in (
            ("scope", "mechanicalDenominator", None),
            ("scope", "mechanicalDenominator", 5),
            ("scope", "uncensused", 1),
            ("scope", "unverified", 1),
            ("scope", "eligibleL4", 2),
            ("scope", "eligibleL4", True),
            ("inventory", "packs", 13),
            ("entityReviews", "unreviewed", 1),
            ("entityReviews", "stale", 1),
            ("entityReviews", "reviewed", 19),
            ("historicalReviewProgress", "complete", 5745),
            ("historicalReviewProgress", "total", 0),
            ("historicalReviewProgress", "partial", 1),
            ("historicalReviewProgress", "pending", 1),
            ("legacyRegister", "partly-linked", 1),
            ("legacyRegister", "unreconciled", 1),
            ("legacyRegister", "reviewed", 40),
            ("modes", "manual-uncovered", 1),
            ("levels", "L4", 2),
            ("backlog", "regression", 1),
            ("backlog", "dependency", 1),
        ):
            with self.subTest(section=section, key=key, value=value):
                aggregate = parity_aggregate()
                aggregate[section][key] = value
                payload = json.dumps(aggregate).encode()
                with patch("scripts.release_gate.read_candidate_coverage", return_value=payload):
                    with self.assertRaises(GateError):
                        self.select(parity_attestation=json.dumps(parity_attestation(payload)))

    def test_v0511_checks_the_findings_under_each_historical_disposition(self):
        self.github.versions[0]["title"] = PARITY_TAG
        for changes in (None, {"reconciled": 40}, {"excluded": 11}, {"total": 50},
                        {"atoms": 54}, {"atoms": 1, "resolutions": {"workflow": 1}},
                        {"resolutions": {"mapped": 54, "source-gap": 1}},
                        {"resolutions": {"mapped": 54, "runtime-gap": 1}},
                        {"resolutions": {"mapped": 54, "regression": 1}},
                        {"resolutions": {"mapped": 54, "unclassified": 1}},
                        {"resolutions": {"mapped": 54, "workflow": True}}):
            with self.subTest(changes=changes):
                aggregate = parity_aggregate()
                if changes is None:
                    del aggregate["historicalRegisterReconciliation"]
                else:
                    aggregate["historicalRegisterReconciliation"].update(changes)
                payload = json.dumps(aggregate).encode()
                with patch("scripts.release_gate.read_candidate_coverage", return_value=payload):
                    with self.assertRaises(GateError):
                        self.select(parity_attestation=json.dumps(parity_attestation(payload)))

    def test_v0511_allows_an_inapplicable_obligation_with_or_without_L4(self):
        self.github.versions[0]["title"] = PARITY_TAG
        for qualified_inapplicable in (0, 1):
            with self.subTest(qualified_inapplicable=qualified_inapplicable):
                aggregate = parity_aggregate()
                aggregate["levels"].update(L0=1 - qualified_inapplicable, L4=3 + qualified_inapplicable)
                payload = json.dumps(aggregate).encode()
                with patch("scripts.release_gate.read_candidate_coverage", return_value=payload):
                    self.assertEqual(self.select(parity_attestation=json.dumps(parity_attestation(payload))).sha, LAST)

    def test_v0511_rejects_stale_candidate_lock_evidence_or_digest(self):
        self.github.versions[0]["title"] = PARITY_TAG
        payload = json.dumps(parity_aggregate()).encode()
        for section, key, value in (
            (None, "candidateSha", LATER),
            (None, "aggregateSha256", "5" * 64),
            (None, "lockSha256", "5" * 64),
            ("qualification", "candidateSha", FIRST),
            ("qualification", "lockSha256", "5" * 64),
            ("qualification", "binarySha256", ""),
            ("qualification", "evidenceSha256", "5" * 64),
            ("audit", "candidateSha", FIRST),
            ("audit", "lockSha256", "5" * 64),
            ("audit", "evidenceSha256", None),
            ("audit", "replaySha256", "5" * 64),
        ):
            with self.subTest(section=section, key=key):
                approval = parity_attestation(payload)
                target = approval[section] if section else approval
                target[key] = value
                with patch("scripts.release_gate.read_candidate_coverage", return_value=payload):
                    with self.assertRaises(GateError):
                        self.select(parity_attestation=json.dumps(approval))

    def test_open_milestone_is_ineligible(self):
        self.github.versions[0]["open"]["totalCount"] = 1
        self.assertIsNone(self.select())

    def test_empty_milestone_is_ineligible(self):
        self.github.versions[0]["closed"]["totalCount"] = 0
        self.assertIsNone(self.select())

    def test_state_change_during_query_is_ineligible(self):
        self.github.members[1][1]["state"] = "OPEN"
        self.assertIsNone(self.select())
        self.github.members[1].pop()
        self.assertIsNone(self.select())

    def test_manually_closed_issue_is_ineligible(self):
        self.github.members[1][1]["timelineItems"]["nodes"][0]["closer"] = None
        self.assertIsNone(self.select())

    def test_completed_reason_is_required(self):
        self.github.members[1][1]["stateReason"] = "NOT_PLANNED"
        self.assertIsNone(self.select())

    def test_latest_closure_must_be_by_merging_in_this_repository(self):
        pr = self.github.members[1][1]["timelineItems"]["nodes"][0]["closer"]
        invalid = [
            ("baseRefName", "dev"),
            ("merged", False),
            ("repository", {"nameWithOwner": "other/Grimoria"}),
            ("mergeCommit", {"oid": OTHER}),
            ("mergedAt", "2026-10-02T12:00:00Z"),
        ]
        for field, invalid_value in invalid:
            with self.subTest(field=field):
                old = pr[field]
                pr[field] = invalid_value
                self.assertIsNone(self.select())
                pr[field] = old

    def test_pr_contract_must_pass_on_relevant_head_and_pr(self):
        key = "pr-contract.yml", "pull_request", "2" * 40
        good = self.github.runs[key][0]
        for changes in (
            {"head_sha": HEAD},
            {"head_branch": "spoof"},
            {"conclusion": "failure"},
            {"pull_requests": [{"number": 999}]},
            {"created_at": "2026-10-02T00:00:00Z"},
        ):
            with self.subTest(changes=changes):
                self.github.runs[key][0] = good | changes
                self.assertIsNone(self.select())
        self.github.runs[key][0] = good
        self.github.jobs[12][0]["conclusion"] = "skipped"
        self.assertIsNone(self.select())

    def test_fondamenta_must_be_successful_push_of_the_exact_commit(self):
        key = "ci.yml", "push", LAST
        good = self.github.runs[key][0]
        for changes in (
            {"head_sha": LATER},
            {"event": "pull_request"},
            {"head_branch": "dev"},
            {"head_repository": {"full_name": "other/Grimoria"}},
            {"conclusion": "failure"},
        ):
            with self.subTest(changes=changes):
                self.github.runs[key][0] = good | changes
                self.assertIsNone(self.select())
        self.github.runs[key][0] = good
        self.github.jobs[13][0]["conclusion"] = "skipped"
        self.assertIsNone(self.select())

    def test_older_success_cannot_mask_newer_in_progress_workflow(self):
        self.github.runs[("ci.yml", "push", LAST)].append(
            run(14, "push", "main", LAST)
            | {"status": "in_progress", "conclusion": None}
        )
        self.assertIsNone(self.select())

    def test_matching_partial_release_resumes_without_moving_tag(self):
        self.github.tags["v0.1.0"] = LAST
        partial = self.select()
        self.assertEqual(partial.sha, LAST)
        self.assertFalse(partial.published)

    def test_published_release_is_skipped_but_can_be_explicitly_resumed(self):
        self.github.tags["v0.1.0"] = LAST
        self.github.releases["v0.1.0"] = {
            "draft": False,
            "prerelease": False,
            "immutable": True,
            "tag_name": "v0.1.0",
            "provenance": {"revision": LAST, "version": "0.1.0"},
        }
        self.assertIsNone(self.select())
        resumed = self.select(resume_tag="v0.1.0")
        self.assertEqual(resumed.sha, LAST)
        self.assertTrue(resumed.published)

    def test_published_release_never_recomputes_historical_issue_set(self):
        self.github.tags["v0.1.0"] = LAST
        self.github.releases["v0.1.0"] = {
            "draft": False,
            "prerelease": False,
            "immutable": True,
            "tag_name": "v0.1.0",
            "provenance": {"revision": LAST, "version": "0.1.0"},
        }
        self.github.versions = [
            self.github.milestone(1, "v0.1", 1),
            self.github.milestone(2, "v0.2", 1),
        ]
        self.github.members = {1: [issue(1, FIRST)], 2: [issue(2, LAST)]}
        self.assertEqual(self.select().tag, "v0.2.0")
        self.github.versions = []
        self.github.runs = {}
        resumed = self.select(resume_tag="v0.1.0")
        self.assertEqual((resumed.sha, resumed.published), (LAST, True))
        with self.assertRaisesRegex(GateError, "v0.1.0"):
            self.select(resume_tag="v0.1.0", expected_sha=FIRST)

    def test_published_release_rejects_mismatched_frozen_provenance(self):
        self.github.tags["v0.1.0"] = LAST
        self.github.releases["v0.1.0"] = {
            "draft": False,
            "prerelease": False,
            "immutable": True,
            "tag_name": "v0.1.0",
            "body": f"Commit: `{LAST}`",
            "provenance": {"revision": FIRST, "version": "0.1.0"},
        }
        with self.assertRaisesRegex(GateError, "v0.1.0"):
            self.select(resume_tag="v0.1.0")

    def test_published_but_mutable_release_is_rejected(self):
        self.github.tags["v0.1.0"] = LAST
        self.github.releases["v0.1.0"] = {
            "draft": False,
            "prerelease": False,
            "immutable": False,
            "tag_name": "v0.1.0",
        }
        with self.assertRaisesRegex(GateError, "v0.1.0"):
            self.select(resume_tag="v0.1.0")

    def test_conflicting_tag_stops_release(self):
        self.github.tags["v0.1.0"] = OTHER
        with self.assertRaisesRegex(GateError, "v0.1.0"):
            self.select()

    def test_conflicting_published_tag_is_not_treated_as_complete(self):
        self.github.tags["v0.1.0"] = OTHER
        self.github.releases["v0.1.0"] = {
            "draft": False,
            "prerelease": False,
            "immutable": True,
            "tag_name": "v0.1.0",
            "provenance": {"revision": LAST, "version": "0.1.0"},
        }
        with self.assertRaisesRegex(GateError, "v0.1.0"):
            self.select()

    def test_validation_requires_original_sha(self):
        self.assertEqual(
            self.select(expected_tag="v0.1.0", expected_sha=LAST).sha, LAST
        )
        self.assertIsNone(self.select(expected_tag="v0.1.0", expected_sha=LATER))

    def test_candidate_older_than_latest_stable_commit_is_rejected(self):
        self.github.versions = [self.github.milestone(1, "v0.3", 2)]
        # A release still constrains ancestry after its milestone is renamed.
        self.publish_previous("v0.2.0", LATER)
        self.github.releases["v0.4.0"] = {"tag_name": "v0.4.0", "draft": True, "prerelease": False}
        self.github.releases["v0.5.0"] = {"tag_name": "v0.5.0", "draft": False, "prerelease": True}
        for options in ({}, {"expected_tag": "v0.3.0", "expected_sha": LAST}):
            with self.subTest(options=options), self.assertRaisesRegex(GateError, "v0.2.0"):
                self.select(**options)

    def test_descendant_of_latest_stable_commit_remains_releasable(self):
        self.github.versions = [self.github.milestone(1, "v0.3", 2)]
        self.publish_previous("v0.2.0", FIRST)
        candidate = self.select(expected_tag="v0.3.0", expected_sha=LAST)
        self.assertEqual((candidate.tag, candidate.sha), ("v0.3.0", LAST))
        self.assertEqual(candidate.ci_run, 13)

    def test_lower_version_can_be_released_or_resumed_without_becoming_latest(self):
        self.publish_previous("v0.10.0", LATER)
        self.assertEqual(self.select().tag, "v0.1.0")
        self.publish_previous("v0.1.0", LAST)
        self.assertTrue(self.select(resume_tag="v0.1.0").published)

    def test_resume_of_highest_version_cannot_promote_older_source(self):
        self.publish_previous("v0.2.0", LATER)
        self.publish_previous("v0.3.0", LAST)
        with self.assertRaisesRegex(GateError, "v0.2.0"):
            self.select(resume_tag="v0.3.0")

    def test_version_collision_fails_closed(self):
        self.github.versions.append(self.github.milestone(2, "v0.1.0", 1))
        with self.assertRaisesRegex(GateError, "v0.1.0"):
            self.select()

    def test_numeric_version_order_and_patch_milestone(self):
        self.github.versions = [self.github.milestone(1, "Other work", 2)]
        self.github.versions += [
            self.github.milestone(10, "v0.10", 2),
            self.github.milestone(2, "v0.2.3", 2),
        ]
        self.github.members[10] = self.github.members[2] = self.github.members[1]
        self.assertEqual(self.select().tag, "v0.2.3")


class ProvenanceTests(unittest.TestCase):
    def test_manifest_must_match_github_asset_size_and_digest(self):
        github = GitHub(REPO, "unused")
        payload = json.dumps({"revision": LAST, "version": "0.1.0"}).encode()
        asset = {
            "id": 99,
            "name": "grimoria-provenance.json",
            "state": "uploaded",
            "size": len(payload),
            "digest": "sha256:" + hashlib.sha256(payload).hexdigest(),
        }
        github.rest = lambda path, **kwargs: payload
        self.assertEqual(github.provenance({"assets": [asset]})["revision"], LAST)
        with self.assertRaisesRegex(GateError, "provenienza"):
            github.provenance({"assets": [asset | {"size": len(payload) + 1}]})
        with self.assertRaisesRegex(GateError, "provenienza"):
            github.provenance({"assets": [asset | {"digest": "sha256:" + "0" * 64}]})


if __name__ == "__main__":
    unittest.main()
