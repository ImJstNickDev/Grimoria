"""Bind qualification and review decisions to immutable local evidence."""

import json
import re
from hashlib import sha256


def attestation(location, root):
    if root is None or not location:
        return None
    try:
        path = (root / location["path"]).resolve()
        if not path.is_relative_to(root.resolve()):
            return None
        data = path.read_bytes()
        if sha256(data).hexdigest() != location["sha256"]:
            return None
        result = json.loads(data)
        return result if isinstance(result, dict) else None
    except (OSError, KeyError, TypeError, ValueError):
        return None


def refs(row):
    return {(r["pack"], r["version"], r["entry"], r["revision"]) for r in row["references"]}


def field(value, pointer):
    if not pointer.startswith("/data/"):
        raise ValueError(f"Structural evidence must point to a data field: {pointer}")
    for part in pointer[1:].split("/"):
        part = part.replace("~1", "/").replace("~0", "~")
        if isinstance(value, dict):
            value = value[part]
        elif isinstance(value, list) and part.isascii() and part.isdigit():
            value = value[int(part)]
        else:
            raise KeyError(pointer)
    return value


def exact_entry(entries, ref):
    pack, version, entry, revision = ref
    row = entries[(pack, version)][entry]
    if row["revision"] != revision:
        raise ValueError("The evidence refers to a different revision")
    return row


def test_run_matches(run, scope):
    expected = set(scope.get("tests", []))
    if not expected or run.get("exitCode") != 0 or run.get("runner") != "cargo-test":
        return False
    command = run["command"]
    if command[:2] != ["cargo", "test"]:
        return False
    lines = set(line.strip() for line in run["stdout"].splitlines())
    return all(name in command and f"test {name} ... ok" in lines for name in expected)


def source_review_matches(artifact, scope, entries, fingerprints):
    expected = set(scope.get("sourceChecks", []))
    facts = artifact["facts"]
    reviewed_entries = {tuple(row["reference"]): row["digest"] for row in artifact["entries"]}
    if not expected or len(facts) != len(expected) or {row["id"] for row in facts} != expected:
        return False
    if len(reviewed_entries) != len(artifact["entries"]) or reviewed_entries != fingerprints:
        return False
    if {tuple(row["reference"]) for row in facts} != fingerprints.keys():
        return False
    return all(json.dumps(field(exact_entry(entries, row["reference"]), row["pointer"]), sort_keys=True, allow_nan=False)
               == json.dumps(row["observed"], sort_keys=True, allow_nan=False) for row in facts)


def migrated_runtime_matches(location, scope, archives, references, root):
    if "runtimeCases" not in scope and "legacyArchives" not in scope:
        return True
    expected_cases = scope.get("runtimeCases", [])
    report = attestation(location, root)
    if not expected_cases or not report or report.get("runner") != "grimoria-effects-http" or report.get("schemaVersion") != 1:
        return False
    binary = report.get("binarySha256", "")
    if len(binary) != 64 or any(character not in "0123456789abcdef" for character in binary):
        return False
    declared_archives = {f"{row['id']}@{row['version']}": row["sha256"] for row in report["archives"]}
    legacy_archives = scope.get("legacyArchives", {})
    if not legacy_archives or len(declared_archives) != len(report["archives"]) or declared_archives != {**legacy_archives, **archives}:
        return False
    actual_cases = {(row["edition"], row["slug"]): row for row in report["cases"]}
    if len(actual_cases) != len(report["cases"]):
        return False
    checks = ("legacyApplied", "duplicateSuppressed", "survivingSourceVerified", "retry", "restart", "removed", "otherPlayerDenied")
    covered_references = set()
    for query in expected_cases:
        row = actual_cases.get((query["edition"], query["slug"]))
        if row is None or any(row[key] != value for key, value in query.items()):
            return False
        candidate = query["declared"]
        legacy = query["legacy"]
        covered_references.add((candidate["packId"], candidate["packVersion"], candidate["entryId"], candidate["revision"]))
        if f"{legacy['packId']}@{legacy['packVersion']}" not in legacy_archives:
            return False
        if not all(row[check] is True for check in checks) or type(row["baseline"]) not in (int, float):
            return False
    return covered_references == references


def cast_runtime_matches(artifact, scope, archives, references, root):
    expected = scope["castRuntime"]
    report = attestation(artifact.get("runtime"), root)
    if not report or (report["schemaVersion"], report["runner"]) != (1, "grimoria-magic-casts-http") or type(report["schemaVersion"]) is not int:
        return False
    run = artifact["run"]
    invocation = report["invocation"]
    if (run["runner"] != report["runner"] or run["exitCode"] != 0 or type(run["exitCode"]) is not int
            or invocation != run["command"] or invocation != expected["invocation"]
            or invocation[:3] != ["node", "mapping/qa_magic_casts.mjs", report["index"]]):
        return False
    if any(not re.fullmatch(pattern, report[key]) or report[key] != expected[key]
           for key, pattern in (("binarySha256", r"[a-f0-9]{64}"), ("productRevision", r"[a-f0-9]{40}"))):
        return False
    if (report["roles"] != {"dm": 2, "players": 3} or report["productDirty"] is not False
            or report["failures"] != [] or any(report[key] is not True for key in ("stableBinary", "sameCommit", "restarted"))):
        return False
    locked = {f"{row['id']}@{row['version']}": row["sha256"] for row in report["archives"]}
    if (len(locked) != len(report["archives"]) or locked != expected["archives"]
            or any(not re.fullmatch(r"[a-f0-9]{64}", digest) for digest in locked.values())
            or any(locked.get(release) != digest for release, digest in archives.items())):
        return False
    cases = {row["id"]: row for row in report["cases"]}
    if len(cases) != len(report["cases"]):
        return False
    case = cases[expected["case"]]
    if any(type(row["revision"]) is not int for row in case["references"]):
        return False
    actual_refs = {(row["packId"], row["packVersion"], row["entryId"], row["revision"]) for row in case["references"]}
    if case["result"] is not True or actual_refs != references or len(actual_refs) != len(case["references"]):
        return False
    assertions = expected["assertions"]
    if not isinstance(assertions, dict) or not assertions.keys() - {"id", "result", "references"}:
        return False
    actual_assertions = {key: case[key] for key in assertions}
    return json.dumps(actual_assertions, sort_keys=True) == json.dumps(assertions, sort_keys=True)


def qualification(proof, obligation, entries, fingerprints, archives, root):
    artifact = attestation(proof.get("artifact"), root)
    if not artifact:
        return None
    try:
        if artifact["schemaVersion"] != 1 or artifact["obligation"] != obligation["id"] or refs(artifact) != refs(obligation):
            return None
        if set(artifact["interactions"]) != set(obligation["interactions"]) or artifact["archives"] != archives:
            return None
        kind = artifact["kind"]
        scope = obligation.get("qualification", {})
        if kind == "qualification-run":
            references = refs(obligation)
            if "castRuntime" in scope:
                if "runtimeCases" not in scope and cast_runtime_matches(artifact, scope, archives, references, root):
                    return kind
            elif (test_run_matches(artifact["run"], scope)
                  and migrated_runtime_matches(artifact.get("runtime"), scope, archives, references, root)):
                return kind
        if kind == "source-review" and source_review_matches(artifact, scope, entries, fingerprints):
            return kind
    except (KeyError, IndexError, TypeError, ValueError):
        return None
    return None


def consultative_review(location, root, entry_key, fingerprint, markers):
    artifact = attestation(location, root)
    if not artifact:
        return False
    return (artifact.get("schemaVersion") == 1 and artifact.get("kind") == "consultative-review"
            and artifact.get("reference") == list(entry_key) and artifact.get("digest") == fingerprint
            and artifact.get("disposition") == "non-operational" and sorted(artifact.get("screenedFamilies", [])) == sorted(markers))


def represented_source_review(location, root, entry_key, fingerprint, archive, representations):
    artifact = attestation(location, root)
    if not artifact:
        return False
    passages = artifact.get("representationPassages")
    return (type(artifact.get("schemaVersion")) is int and artifact["schemaVersion"] == 1
            and artifact.get("kind") == "represented-source-review"
            and artifact.get("reference") == list(entry_key) and artifact.get("digest") == fingerprint
            and artifact.get("archiveSha256") == archive and artifact.get("representedBy") == representations
            and isinstance(passages, dict) and bool(passages)
            and all(isinstance(locator, str) and "#" in locator and isinstance(digest, str)
                    and re.fullmatch(r"[a-f0-9]{64}", digest) for locator, digest in passages.items()))


def legacy_register_matches(location, root, registry):
    artifact = attestation(location, root)
    if not artifact:
        return False
    try:
        declared = {row["id"]: row["state"] for row in artifact["mechanics"]}
        return len(declared) == len(artifact["mechanics"]) and declared == {row["id"]: row["mode"] for row in registry}
    except (KeyError, TypeError):
        return False
