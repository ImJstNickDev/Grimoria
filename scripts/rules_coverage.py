#!/usr/bin/env python3
"""Verify exact Compendium releases and report an explicitly scoped rules census."""

import argparse
from base64 import b64encode
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
from hashlib import file_digest, sha256
from io import StringIO
from itertools import chain
import json
from pathlib import Path
import re
import subprocess
import tempfile
from zipfile import ZipFile

from rules_coverage_inventory import entity_digest, obligation_digest, reconcile
from rules_coverage_evidence import exact_entry, field, qualification, refs as exact_references
from rules_coverage_sources import reviewed_sources

LEVELS = ("L0", "L1", "L2", "L3", "L4")
MODES = ("automatic", "interactive", "assisted", "manual-uncovered", "not-applicable")
GAPS = ("uncensused", "unverified")


def digest(path):
    with path.open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


def read(path):
    return json.loads(path.read_text(encoding="utf-8"))


def json_text(data):
    return json.dumps(data, ensure_ascii=False, indent=2, sort_keys=True, allow_nan=False) + "\n"


@contextmanager
def atomic_text(path):
    path = path.resolve()
    with tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", dir=path.parent, delete=False) as stream:
        temporary = Path(stream.name)
        try:
            yield stream
            stream.close()
            temporary.replace(path)
        finally:
            temporary.unlink(missing_ok=True)


def write_json_chunks(stream, encoder, value, *, script=False):
    chunks = []
    length = 0
    for chunk in encoder.iterencode(value):
        chunks.append(chunk)
        length += len(chunk)
        if length >= 32768:
            text = "".join(chunks)
            stream.write(text.replace("<", "\\u003c") if script else text)
            chunks.clear()
            length = 0
    text = "".join(chunks)
    stream.write(text.replace("<", "\\u003c") if script else text)


def write_json(path, value):
    encoder = json.JSONEncoder(ensure_ascii=False, indent=2, sort_keys=True, allow_nan=False)
    with atomic_text(path) as stream:
        write_json_chunks(stream, encoder, value)
        stream.write("\n")


def load_packs(root, index_paths):
    packs = {}
    for index_path in index_paths:
        for pack_id, record in read(index_path).items():
            key = pack_id, record["version"]
            archive_path = root / record["path"]
            if not archive_path.resolve().is_relative_to(root.resolve()):
                raise ValueError(f"Archive outside corpus root: {key}")
            archive_hash = digest(archive_path)
            if archive_hash != record["sha256"]:
                raise ValueError(f"Archive digest mismatch: {key}")
            with ZipFile(archive_path) as archive:
                manifest = json.loads(archive.read("manifest.json"))
                entries = json.loads(archive.read("entries.json"))
            if (manifest["id"], manifest["version"]) != key:
                raise ValueError(f"Manifest identity mismatch: {key}")
            if manifest["dependencies"] != record["dependencies"]:
                raise ValueError(f"Manifest dependencies mismatch: {key}")
            if len(entries) != record["counts"]["entries"]:
                raise ValueError(f"Index entry count mismatch: {key}")
            if key in packs and packs[key]["sha256"] != archive_hash:
                raise ValueError(f"Conflicting archives for release: {key}")
            packs[key] = {"manifest": manifest, "entries": entries, "sha256": archive_hash,
                          "archive": archive_path}
    if not packs:
        raise ValueError("An exact pack index must contain at least one release")
    for key in packs:
        dependency_closure(key, packs)
    return packs


def dependency_closure(key, packs, trail=()):
    if key in trail:
        raise ValueError(f"Dependency cycle: {key}")
    if key not in packs:
        raise ValueError(f"Missing exact dependency: {key}")
    closure = set()
    for dependency in packs[key]["manifest"]["dependencies"]:
        required = dependency["id"], dependency["version"]
        closure.add(required)
        closure.update(dependency_closure(required, packs, (*trail, key)))
    return closure


def validate_packs(cli, packs):
    if len({key[0] for key in packs}) != len(packs):
        raise ValueError("A campaign snapshot must select one release per pack")
    entries = [row["id"] for pack in packs.values() for row in pack["entries"]]
    if len(set(entries)) != len(entries):
        raise ValueError("A campaign snapshot contains duplicate entry identifiers")

    def validate(key):
        arguments = [cli, "validate", packs[key]["archive"]]
        closure = sorted(dependency_closure(key, packs))
        with tempfile.TemporaryDirectory(prefix="grimoria-coverage-") as temporary:
            if closure:
                available = [{name: packs[dep][name] for name in ("manifest", "entries")} for dep in closure]
                dependency_file = Path(temporary) / "dependencies.json"
                dependency_file.write_text(json.dumps(available, ensure_ascii=False, separators=(",", ":")), encoding="utf-8")
                arguments.append(dependency_file)
            result = subprocess.run(arguments, check=False, capture_output=True, text=True)
        if result.returncode:
            raise ValueError(f"Invalid archive or references {key}\n{result.stderr}{result.stdout}")

    with ThreadPoolExecutor(max_workers=2) as pool:
        list(pool.map(validate, sorted(packs)))


def by_id(items):
    index = {item["id"]: item for item in items}
    if len(index) != len(items):
        raise ValueError("An identifier was declared more than once")
    return index


def has_field(value, pointer):
    try:
        return field(value, pointer) not in (None, {}, [], "")
    except (KeyError, IndexError):
        return False


def matches_requirement(proof, stage, obligation_id, references, archives):
    if (not proof or proof["level"] != stage or proof["obligation"] != obligation_id
            or proof["result"] != "passed" or proof.get("archives") != archives):
        return False
    try:
        return exact_references(proof) == references
    except (KeyError, TypeError, ValueError):
        return False


def reference_archives(references, packs):
    return {f"{pack}@{version}": packs[(pack, version)]["sha256"] for pack, version, _, _ in references}


def evaluate(obligation, entries, proofs, packs, artifact_root):
    if obligation["mode"] not in MODES:
        raise ValueError(f"Unknown operation mode: {obligation['mode']}")
    if obligation["mode"] == "not-applicable" and not obligation.get("reason", "").strip():
        raise ValueError(f"A reason is required for not-applicable: {obligation['id']}")
    if not obligation["references"]:
        raise ValueError(f"A censused obligation needs an exact source: {obligation['id']}")
    field_checks = []
    for ref in obligation["references"]:
        row = entries.get((ref["pack"], ref["version"]), {}).get(ref["entry"])
        if row is None or row["revision"] != ref["revision"]:
            raise ValueError(f"Unknown entry or mismatched revision for {obligation['id']}: {ref}")
        field_checks.extend(has_field(row, pointer) for pointer in ref.get("requiredPaths", []))
    level = "L1" if field_checks and all(field_checks) else "L0"
    requirements = obligation["requirements"]
    if set(requirements) - set(LEVELS[2:]):
        raise ValueError(f"Unknown evidence level for {obligation['id']}")
    references = exact_references(obligation)
    archives = reference_archives(references, packs)
    missing = []
    for previous, stage in zip(LEVELS[1:], LEVELS[2:]):
        required = requirements.get(stage, [])
        incomplete = [proof_id for proof_id in required
                      if not matches_requirement(proofs.get(proof_id), stage, obligation["id"], references, archives)]
        if stage == "L4" and level == previous and len(incomplete) < len(required):
            fingerprints = {ref: entity_digest(exact_entry(entries, ref)) for ref in references}
            selected_archives = {f"{pack}@{version}": row["sha256"] for (pack, version), row in packs.items()}
            eligible = set(required).difference(incomplete)
            kinds = set()
            for proof_id in sorted(eligible):
                kind = qualification(proofs[proof_id], obligation, entries, fingerprints, archives,
                                     artifact_root, selected_archives)
                if kind is None:
                    incomplete.append(proof_id)
                else:
                    kinds.add(kind)
            if not incomplete and kinds != {"source-review", "qualification-run"}:
                incomplete = required
        missing.extend(incomplete)
        if level == previous and required and not incomplete:
            level = stage
    return {**obligation, "level": level, "missingProofs": sorted(set(missing))}


def audit(packs, configuration, proofs, artifact_root=None):
    if configuration["schemaVersion"] != 1:
        raise ValueError("Unsupported coverage framework version")
    entries = {key: by_id(pack["entries"]) for key, pack in packs.items()}
    obligations = by_id(configuration["obligations"])
    registry = by_id(proofs)
    if any(row["level"] not in LEVELS[2:] or row["result"] not in ("passed", "failed")
           or not row["description"].strip() for row in proofs):
        raise ValueError("Invalid proof type, result or description")
    for obligation in obligations.values():
        for interaction in obligation["interactions"]:
            if interaction == obligation["id"] or interaction not in obligations:
                raise ValueError(f"Invalid interaction {interaction} in {obligation['id']}")
    evaluated = [evaluate(row, entries, registry, packs, artifact_root) for _, row in sorted(obligations.items())]
    gaps = sorted(configuration["sourceGaps"], key=lambda row: row["source"])
    if any(row["status"] not in GAPS or not row["reason"].strip() for row in gaps):
        raise ValueError("Each source gap needs a valid status and a reason")
    if len({row["source"] for row in gaps}) != len(gaps):
        raise ValueError("A source gap was declared more than once")
    citations = configuration.get("textualCitations", {"selectedSource": 0, "externalSource": 0})
    if set(citations) != {"selectedSource", "externalSource"} or any(type(count) is not int or count < 0 for count in citations.values()):
        raise ValueError("Textual citation counts must be non-negative integers")
    gaps, external = reviewed_sources(packs, gaps, configuration.get("externalSourceReview"), artifact_root)
    inventory = reconcile(packs, {**configuration, "sourceGaps": gaps}, evaluated, artifact_root)
    if external and external["status"] == "stale":
        inventory["reconciled"] = False
    if configuration["mechanicalDenominatorKnown"] and not inventory["reconciled"]:
        raise ValueError("An unreconciled scope cannot have a known denominator")
    eligible = sum(row["mode"] != "not-applicable" for row in evaluated)
    return {
        "schemaVersion": 1,
        "label": configuration["label"],
        "provenance": configuration.get("provenance", {}),
        "scope": {
            "censusedObligations": len(evaluated),
            "eligibleCensusedObligations": eligible,
            "mechanicalDenominator": eligible if configuration["mechanicalDenominatorKnown"] else None,
            "sourceGaps": gaps,
            **({"externalSourceReview": external} if external else {}),
            "textualCitations": citations,
        },
        "packs": [pack_summary(key, pack) for key, pack in sorted(packs.items())],
        "obligations": evaluated,
        "proofs": sorted(proofs, key=lambda row: row["id"]),
        **inventory,
    }


def pack_summary(key, pack):
    entries = pack["entries"]
    relations = Counter(relation["kind"] for row in entries for relation in row["relations"])
    return {
        "id": key[0], "name": pack["manifest"].get("name", key[0]), "version": key[1], "sha256": pack["sha256"],
        "dependencies": pack["manifest"]["dependencies"],
        "entries": len(entries),
        "kinds": dict(Counter(row["kind"] for row in entries)),
        "structuredEntries": sum(bool(row["data"]) for row in entries),
        "relations": dict(relations),
        "variants": [{"entry": row["id"], "revision": row["revision"], "target": relation["target"]}
                     for row in entries for relation in row["relations"] if relation["kind"] in ("variantOf", "revisionOf")],
    }


def public_summary(report, *, parity=False):
    scope, packs, obligations = (report[key] for key in ("scope", "packs", "obligations"))
    summary = {
        "schemaVersion": 1,
        "inventory": {
            "packs": len({pack["id"] for pack in packs}),
            "releases": len(packs),
            "entries": sum(pack["entries"] for pack in packs),
            "structuredEntries": sum(pack["structuredEntries"] for pack in packs),
            "variantLinks": sum(len(pack["variants"]) for pack in packs),
            "dependencies": sum(len(pack["dependencies"]) for pack in packs),
            "relations": sum(sum(pack["relations"].values()) for pack in packs),
        },
        "scope": {
            "censusedObligations": scope["censusedObligations"],
            "eligibleCensusedObligations": scope["eligibleCensusedObligations"],
            "mechanicalDenominator": scope["mechanicalDenominator"],
            **{status: sum(row["status"] == status for row in scope["sourceGaps"]) for status in GAPS},
        },
        "levels": {level: sum(row["level"] == level for row in obligations) for level in LEVELS},
        "modes": {mode: sum(row["mode"] == mode for row in obligations) for mode in MODES},
        "textualCitations": {location: scope["textualCitations"][location] for location in ("selectedSource", "externalSource")},
        "missingProofObligations": sum(bool(row["missingProofs"]) for row in obligations),
        "entityReviews": {status: sum(row["status"] == status for row in report["entities"])
                          for status in ("reviewed", "consultative", "unreviewed", "stale")},
        "legacyRegister": {status: sum(row["status"] == status for row in report["legacyRegister"])
                           for status in ("reviewed", "partly-linked", "unreconciled", "out-of-scope")},
        "backlog": report["backlog"],
    }
    if external := scope.get("externalSourceReview"):
        summary["externalSourceReview"] = {"status": external["status"],
                                           "decisions": dict(sorted(Counter(row["decision"] for row in external["sources"]).items()))}
    if parity:
        # Use the UTF-8 bytes from json_text (sorted keys, two-space indent and a final LF).
        lock = [{key: row[key] for key in ("id", "version", "sha256")}
                for row in sorted(packs, key=lambda row: (row["id"], row["version"]))]
        summary["lockSha256"] = sha256(json_text(lock).encode("utf-8")).hexdigest()
        if "historicalReviewProgress" in report:
            progress = report["historicalReviewProgress"]
            counts = {key: progress[key] for key in ("total", "complete", "partial", "pending")}
            if (any(type(value) is not int or value < 0 for value in counts.values())
                    or counts["total"] != counts["complete"] + counts["partial"] + counts["pending"]):
                raise ValueError("Historical source review counts do not reconcile")
            summary["historicalReviewProgress"] = counts
        summary["scope"]["eligibleL4"] = sum(row["level"] == "L4" and row["mode"] != "not-applicable"
                                            for row in obligations)
    return summary


def render_dashboard(stream, reports):
    scripts = Path(__file__).parent
    product = scripts.parent
    assets = scripts / "rules_coverage_dashboard_assets"
    web = product / "apps/web/public"

    def data_uri(path, mime):
        return f"data:{mime};base64," + b64encode(path.read_bytes()).decode("ascii")

    def safe_json(value):
        return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":"), allow_nan=False).replace("<", "\\u003c")

    def write_reports():
        encoder = json.JSONEncoder(ensure_ascii=False, sort_keys=True, separators=(",", ":"), allow_nan=False)
        stream.write("[")
        separator = ""
        for report in reports:
            stream.write(separator)
            write_json_chunks(stream, encoder, report, script=True)
            # Release a file-backed report before the iterator loads the next one.
            del report
            separator = ","
        stream.write("]")

    styles = (scripts / "rules_coverage_dashboard.css").read_text(encoding="utf-8")
    styles = styles.replace("{{MARCELLUS}}", data_uri(assets / "marcellus.woff2", "font/woff2"))
    styles = styles.replace("{{DM_SANS}}", data_uri(assets / "dm-sans.woff2", "font/woff2"))
    compiled = {
        "REGISTRY": safe_json(read(product / "contracts/rules/registry.v1.json")),
        "TOKENS": (web / "design-tokens.css").read_text(encoding="utf-8"),
        "STYLES": styles,
        "ICON": data_uri(web / "icons/grimoria-192.png", "image/png"),
        "MODEL": (scripts / "rules_coverage_dashboard_model.js").read_text(encoding="utf-8"),
        "APPLICATION": (scripts / "rules_coverage_dashboard.js").read_text(encoding="utf-8"),
    }
    template = (scripts / "rules_coverage_dashboard.html").read_text(encoding="utf-8")
    if template.count("{{REPORTS}}") != 1:
        raise ValueError("The dashboard template requires one reports placeholder")
    start = 0
    for placeholder in re.finditer(r"\{\{([A-Z_]+)\}\}", template):
        stream.write(template[start:placeholder.start()])
        if placeholder[1] == "REPORTS":
            write_reports()
        else:
            stream.write(compiled[placeholder[1]])
        start = placeholder.end()
    stream.write(template[start:])


def dashboard(current, history):
    stream = StringIO()
    render_dashboard(stream, chain((current,), history))
    return stream.getvalue()


def write_dashboard(path, reports):
    with atomic_text(path) as stream:
        render_dashboard(stream, reports)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path)
    parser.add_argument("--index", type=Path, action="append")
    parser.add_argument("--cli", type=Path)
    parser.add_argument("--configuration", type=Path)
    parser.add_argument("--proofs", type=Path)
    parser.add_argument("--artifact-root", type=Path)
    parser.add_argument("--report", type=Path)
    parser.add_argument("--summary", type=Path)
    parser.add_argument("--dashboard", type=Path)
    parser.add_argument("--history", type=Path, action="append", default=[])
    parser.add_argument("--parity-summary", action="store_true", help="Include the lock digest and eligible L4 count")
    parser.add_argument("--render-report", type=Path, help="Build the dashboard from a previously verified report")
    args = parser.parse_args()

    if args.render_report:
        if not args.dashboard:
            parser.error("--render-report needs --dashboard")
        write_dashboard(args.dashboard, map(read, chain((args.render_report,), args.history)))
        return

    required = ("root", "index", "cli", "configuration", "proofs", "report", "summary")
    missing = [f"--{name}" for name in required if getattr(args, name) is None]
    if missing:
        parser.error("the following arguments are required for an audit: " + ", ".join(missing))

    packs = load_packs(args.root, args.index)
    validate_packs(args.cli.resolve(), packs)
    report = audit(packs, read(args.configuration), read(args.proofs), args.artifact_root)
    write_json(args.report, report)
    write_json(args.summary, public_summary(report, parity=args.parity_summary))
    if args.dashboard:
        write_dashboard(args.dashboard, chain((report,), map(read, args.history)))


if __name__ == "__main__":
    main()
