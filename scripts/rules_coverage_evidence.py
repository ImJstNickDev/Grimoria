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
    if any(type(r["revision"]) is not int or r["revision"] < 1 for r in row["references"]):
        raise ValueError("An evidence reference requires a positive integer revision")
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
    if type(revision) is not int or row["revision"] != revision:
        raise ValueError("The evidence refers to a different revision")
    return row


def test_run_matches(run, scope):
    expected = set(scope.get("tests", []))
    if (not expected or type(run.get("exitCode")) is not int or run["exitCode"] != 0
            or run.get("runner") != "cargo-test"):
        return False
    command = run["command"]
    if command[:2] != ["cargo", "test"]:
        return False
    lines = set(line.strip() for line in run["stdout"].splitlines())
    return all(name in command and f"test {name} ... ok" in lines for name in expected)


def source_review_matches(artifact, scope, entries, fingerprints):
    expected = set(scope.get("sourceChecks", []))
    facts = artifact["facts"]
    if any(len(row["reference"]) != 4 or type(row["reference"][3]) is not int for row in artifact["entries"]):
        return False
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



HTTP_RUNNER = "grimoria-http-qualification"
HEX_DIGEST = re.compile(r"[a-f0-9]{64}")
HTTP_ID = re.compile(r"[a-z][a-z0-9._-]*")
HTTP_METHODS = {"GET", "POST", "PUT", "PATCH", "DELETE"}


def same_json(actual, expected):
    return json.dumps(actual, sort_keys=True, allow_nan=False) == json.dumps(expected, sort_keys=True, allow_nan=False)


def indexed(rows, key):
    result = {key(row): row for row in rows}
    if len(result) != len(rows):
        raise ValueError("An evidence identity was repeated")
    return result


def json_pointer(value, pointer):
    if not pointer.startswith("/"):
        raise ValueError("An observation needs an exact JSON pointer")
    for token in pointer[1:].split("/"):
        token = token.replace("~1", "/").replace("~0", "~")
        value = value[int(token)] if isinstance(value, list) and token.isascii() and token.isdigit() else value[token]
    return value


def path_matches(path, template):
    if not isinstance(path, str) or not isinstance(template, str) or not path.startswith("/") or "?" in path or "#" in path:
        return False
    actual = path.split("/")
    expected = template.split("/")
    return len(actual) == len(expected) and all(
        re.fullmatch(r"[a-zA-Z0-9._-]+", part) is not None if label == "{id}" else part == label
        for part, label in zip(actual, expected, strict=True)
    )



def query_matches(query, expected):
    return (isinstance(expected, dict) and query.keys() == expected.keys()
            and all(isinstance(value, str) and (re.fullmatch(r"[a-zA-Z0-9._-]+", value)
                                                 if expected[key] == "{id}" else value == expected[key])
                    for key, value in query.items()))

def observed_fact(frame, pointer, value):
    if not 200 <= frame["response"]["status"] < 300:
        return False
    if pointer.rsplit("/", 1)[-1] in {"result", "success", "status", "passed"}:
        return False
    if isinstance(value, dict):
        return any(observed_fact(frame, f"{pointer}/{name}", item) for name, item in value.items())
    if isinstance(value, list):
        return any(observed_fact(frame, f"{pointer}/{index}", item) for index, item in enumerate(value))
    return type(value) in {int, float} or (isinstance(value, str)
            and value.strip().casefold() not in {"", "ok", "pass", "passed", "success", "true"})


def contains_text(value, text):
    if isinstance(value, dict):
        return any(contains_text(item, text) for item in value.values())
    if isinstance(value, list):
        return any(contains_text(item, text) for item in value)
    return value == text


def http_frames_match(actual, expected):
    if set(actual) != {"id", "actor", "request", "response"}:
        return False
    actor, request, response = actual["actor"], actual["request"], actual["response"]
    return (
        set(actor) == {"kind", "identity"} and actor["kind"] == expected["role"]
        and isinstance(actor["identity"], str) and bool(actor["identity"].strip())
        and {"method", "path", "body"} <= set(request) <= {"method", "path", "body", "query"}
        and request["method"] in HTTP_METHODS
        and request["method"] == expected["method"] and path_matches(request["path"], expected["path"])
        and isinstance(request.get("query", {}), dict) and query_matches(request.get("query", {}), expected.get("query", {}))
        and set(response) == {"status", "body"} and type(response["status"]) is int
        and response["status"] == expected["status"]
    )


def http_checks_match(checks, frames, parameters):
    kinds = set()
    observations = set()
    order = {identifier: index for index, identifier in enumerate(frames)}
    for check in checks.values():
        kind, pointer = check["kind"], check["pointer"]
        if not isinstance(pointer, str):
            return False
        if kind in {"value", "parameter"}:
            if not pointer.startswith(("/response/body/", "/request/body/")):
                raise ValueError("An assertion must address a captured request or response field")
            value = json_pointer(frames[check["capture"]], pointer)
            expected = parameters[check["parameter"]] if kind == "parameter" else check["value"]
            if kind == "parameter" and not pointer.startswith("/response/body/"):
                return False
            if not same_json(value, expected):
                return False
            if pointer.startswith("/response/body/") and observed_fact(frames[check["capture"]], pointer, value):
                observations.add((check["capture"], pointer))
        elif kind == "absent":
            capture = frames[check["capture"]]
            text = check["value"]
            if (not pointer.startswith("/response/body/") or not 200 <= capture["response"]["status"] < 300
                    or not isinstance(text, str) or not text.strip()):
                return False
            value = json_pointer(capture, pointer)
            if not isinstance(value, (dict, list)) or contains_text(value, text):
                return False
        elif kind in {"change", "unchanged"}:
            before, operation, after = (frames[check[key]] for key in ("before", "operation", "after"))
            if (not pointer.startswith("/response/body/") or before["request"] != after["request"]
                    or before["request"]["method"] != "GET" or before["actor"] != after["actor"]
                    or before["response"]["status"] != 200 or after["response"]["status"] != 200
                    or operation["request"]["method"] == "GET"
                    or not order[before["id"]] < order[operation["id"]] < order[after["id"]]
                    or kind == "change" and not 200 <= operation["response"]["status"] < 300):
                return False
            previous, following = json_pointer(before, pointer), json_pointer(after, pointer)
            if (not same_json(previous, check["from"]) or not same_json(following, check["to"])
                    or (kind == "change") == same_json(previous, following)):
                return False
            if observed_fact(before, pointer, previous) or observed_fact(after, pointer, following):
                observations.update((frame["id"], pointer) for frame in (before, after))
        else:
            return False
        kinds.add(kind)
    return bool(observations) and "parameter" in kinds


def http_case_matches(declared, captured, entries, root):
    if set(captured) != {"id", "references", "trace"} or refs(captured) != refs(declared):
        return False
    if (len(refs(captured)) != len(captured["references"]) or not refs(declared)
            or any(type(ref["revision"]) is not int for ref in captured["references"] + declared["references"])):
        return False
    transcript = attestation(captured["trace"], root)
    if not transcript or set(transcript) != {"schemaVersion", "case", "frames"} or type(transcript["schemaVersion"]) is not int or transcript["schemaVersion"] != 1 or transcript["case"] != declared["id"]:
        return False
    parameters = {}
    source_refs = set()
    for parameter in indexed(declared["parameters"], lambda row: row["id"]).values():
        reference = tuple(parameter["reference"][key] for key in ("pack", "version", "entry", "revision"))
        if type(reference[-1]) is not int or reference not in refs(declared):
            return False
        current = field(exact_entry(entries, reference), parameter["pointer"])
        if not same_json(current, parameter["value"]):
            return False
        source_refs.add(reference)
        parameters[parameter["id"]] = current
    if not parameters or source_refs != refs(declared):
        return False
    frames = indexed(transcript["frames"], lambda row: row["id"])
    expected = indexed(declared["captures"], lambda row: row["id"])
    if list(expected) != list(frames) or not expected or any(not http_frames_match(frames[key], value) for key, value in expected.items()):
        return False
    roles = {}
    for capture in frames.values():
        actor = capture["actor"]
        roles.setdefault(actor["kind"], set()).add(actor["identity"])
    if len(set.union(*roles.values())) != sum(map(len, roles.values())):
        return False
    checks = indexed(declared["checks"], lambda row: row["id"])
    if not http_checks_match(checks, frames, parameters):
        return False
    for interaction, witnessed in declared["interactionChecks"].items():
        if not witnessed or set(witnessed) - checks.keys():
            return False
    permits = [frame for frame in frames.values() if 200 <= frame["response"]["status"] < 300]
    negatives = [frame for frame in frames.values() if 400 <= frame["response"]["status"] < 500]
    denied = [frame for frame in negatives if frame["response"]["status"] in {401, 403, 404}]
    checks_by_kind = {value["kind"] for value in checks.values()}
    required = set(declared["requires"])
    if not permits or not required or not required <= {"negative", "permission", "change", "unchanged"}:
        return False
    if "negative" in required and not negatives:
        return False
    if "permission" in required and not any(
            tested["actor"]["kind"] != allowed["actor"]["kind"]
            and tested["request"] == allowed["request"]
            for tested in denied for allowed in permits):
        return False
    return (required & {"change", "unchanged"}) <= checks_by_kind


def parameterized_runtime_matches(artifact, scope, obligation, entries, selected_archives, root):
    required = scope["parameterizedRuntime"]
    runtime = attestation(artifact.get("runtime"), root)
    if not runtime or set(runtime) != {"schemaVersion", "runner", "command", "exitCode", "productRevision", "binarySha256", "lockIndex", "buildProvenance", "executionArchives", "cases"}:
        return False
    if (type(runtime["schemaVersion"]) is not int or runtime["schemaVersion"] != 1
            or runtime["runner"] != HTTP_RUNNER or type(runtime["exitCode"]) is not int or runtime["exitCode"] != 0
            or runtime["command"] != required["command"] or len(runtime["command"]) < 2
            or runtime["productRevision"] != required["productRevision"] or not re.fullmatch(r"[a-f0-9]{40}", runtime["productRevision"])
            or runtime["binarySha256"] != required["binarySha256"] or not HEX_DIGEST.fullmatch(runtime["binarySha256"])):
        return False
    lock = attestation(runtime["lockIndex"], root)
    build = attestation(runtime["buildProvenance"], root)
    if (not lock or not build or runtime["lockIndex"]["sha256"] != required["lockSha256"]
            or build["lockSha256"] != required["lockSha256"] or build["commit"] != runtime["productRevision"]
            or build["binaries"]["grimoria-server"] != runtime["binarySha256"] or not re.fullmatch(r"[a-f0-9]{40}", build["tree"])):
        return False
    lock_archives = {f"{pack}@{record['version']}": record["sha256"] for pack, record in lock.items()}
    if lock_archives != selected_archives:
        return False
    exercised = runtime["executionArchives"]
    if (not exercised or exercised != required["executionArchives"]
            or any(lock_archives.get(release) != digest for release, digest in exercised.items())
            or any(f"{pack}@{version}" not in exercised for pack, version, _, _ in refs(obligation))):
        return False
    for release, packed in lock.items():
        if f"{release}@{packed['version']}" in exercised and any(
                f"{dep['id']}@{dep['version']}" not in exercised for dep in packed.get("dependencies", [])):
            return False
    expected = indexed(required["cases"], lambda row: row["id"])
    actual = indexed(runtime["cases"], lambda row: row["id"])
    if not expected or expected.keys() != actual.keys() or any(not HTTP_ID.fullmatch(key) for key in expected):
        return False
    if set.union(*(refs(row) for row in expected.values())) != refs(obligation):
        return False
    if set().union(*(row["interactionChecks"].keys() for row in expected.values())) != set(obligation["interactions"]):
        return False
    return all(http_case_matches(case, actual[key], entries, root) for key, case in expected.items())

def qualification(proof, obligation, entries, fingerprints, archives, root, selected_archives=None):
    artifact = attestation(proof.get("artifact"), root)
    if not artifact:
        return None
    try:
        if (type(artifact["schemaVersion"]) is not int or artifact["schemaVersion"] != 1
                or artifact["obligation"] != obligation["id"] or refs(artifact) != refs(obligation)):
            return None
        if set(artifact["interactions"]) != set(obligation["interactions"]) or artifact["archives"] != archives:
            return None
        kind = artifact["kind"]
        scope = obligation.get("qualification", {})
        if kind == "qualification-run":
            references = refs(obligation)
            if "parameterizedRuntime" in scope:
                if (not {"castRuntime", "runtimeCases", "legacyArchives"}.intersection(scope)
                        and parameterized_runtime_matches(artifact, scope, obligation, entries, selected_archives, root)):
                    return kind
            elif "castRuntime" in scope:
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
    families = artifact.get("screenedFamilies")
    return (type(artifact.get("schemaVersion")) is int and artifact["schemaVersion"] == 1
            and artifact.get("kind") == "consultative-review" and same_json(artifact.get("reference"), list(entry_key))
            and artifact.get("digest") == fingerprint and artifact.get("disposition") == "non-operational"
            and isinstance(families, list) and all(isinstance(name, str) for name in families)
            and sorted(families) == sorted(markers))


def represented_source_review(location, root, entry_key, fingerprint, archive, representations):
    artifact = attestation(location, root)
    if not artifact:
        return False
    passages = artifact.get("representationPassages")
    return (type(artifact.get("schemaVersion")) is int and artifact["schemaVersion"] == 1
            and artifact.get("kind") == "represented-source-review"
            and same_json(artifact.get("reference"), list(entry_key)) and artifact.get("digest") == fingerprint
            and artifact.get("archiveSha256") == archive and same_json(artifact.get("representedBy"), representations)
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
