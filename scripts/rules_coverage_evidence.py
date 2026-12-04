"""Bind qualification and review decisions to immutable local evidence."""

import json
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
    if not expected or {row["id"] for row in artifact["facts"]} != expected:
        return False
    if {tuple(row["reference"]): row["digest"] for row in artifact["entries"]} != fingerprints:
        return False
    return all(tuple(row["reference"]) in fingerprints
               and field(exact_entry(entries, row["reference"]), row["pointer"]) == row["observed"]
               for row in artifact["facts"])


def migrated_runtime_matches(location, scope, archives, references, root):
    expected_cases = scope.get("runtimeCases", [])
    if not expected_cases:
        return True
    report = attestation(location, root)
    if not report or report.get("runner") != "grimoria-effects-http" or report.get("schemaVersion") != 1:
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
    for query in expected_cases:
        row = actual_cases[(query["edition"], query["slug"])]
        if any(row[key] != value for key, value in query.items()):
            return False
        candidate = row["declared"]
        legacy = row["legacy"]
        if (candidate["packId"] != f"official.phb-{query['edition']}"
                or candidate["entryId"] != f"spell.phb-{query['edition']}.n-1-{query['slug']}"
                or (candidate["packId"], candidate["packVersion"], candidate["entryId"], candidate["revision"]) not in references):
            return False
        if (legacy["packId"], legacy["packVersion"], legacy["entryId"], legacy["revision"]) != (
            candidate["packId"], "1.3.0", candidate["entryId"], 3,
        ):
            return False
        if not all(row[check] is True for check in checks) or type(row["baseline"]) not in (int, float):
            return False
    return True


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
        if (kind == "qualification-run" and test_run_matches(artifact["run"], scope)
                and migrated_runtime_matches(artifact.get("runtime"), scope, archives, refs(obligation), root)):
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


def legacy_register_matches(location, root, registry):
    artifact = attestation(location, root)
    if not artifact:
        return False
    try:
        declared = {row["id"]: row["state"] for row in artifact["mechanics"]}
        return len(declared) == len(artifact["mechanics"]) and declared == {row["id"]: row["mode"] for row in registry}
    except (KeyError, TypeError):
        return False
