"""Resolve a reviewed external citation against the exact selected pack releases."""

from rules_coverage_evidence import attestation


CONTEXT = {"context-only", "outside-lock-no-inbound-citation"}
DEPENDENCIES = {"optional-external-operation", "selected-mechanics-dependency", "selected-reprint-located"}


def reviewed_sources(packs, original_gaps, location, root):
    if location is None:
        return original_gaps, None
    original = {row["source"]: row for row in original_gaps}
    receipt = attestation(location, root)
    lock = {f"{pid}@{version}": data["sha256"] for (pid, version), data in packs.items()}
    if not receipt or receipt.get("archives") != lock:
        return original_gaps, {"status": "stale", "sources": []}
    if (type(receipt.get("schemaVersion")) is not int or receipt["schemaVersion"] != 1
            or receipt.get("kind") != "external-source-review"):
        raise ValueError("Invalid external source review receipt")
    pending = dict(original)
    decisions = []
    seen = set()
    for row in receipt["sources"]:
        name = row["source"]
        if (name in seen or name not in original or original[name] != row["prior"]
                or row["decision"] not in CONTEXT | DEPENDENCIES
                or type(row["citationGroups"]) is not int or row["citationGroups"] < 0
                or (row["citationGroups"] == 0) != (row["decision"] == "outside-lock-no-inbound-citation")
                or not row["reason"].strip() or not row["remaining"].strip()):
            raise ValueError(f"Unverified or duplicate external source decision: {name}")
        seen.add(name)
        if row["decision"] in CONTEXT:
            del pending[name]
        else:
            pending[name] = {**original[name], "reason": row["remaining"]}
        decisions.append({key: row[key] for key in ("source", "decision", "citationGroups", "reason", "remaining")})
    return sorted(pending.values(), key=lambda row: row["source"]), {
        "status": "verified",
        "sha256": location["sha256"],
        "sources": sorted(decisions, key=lambda row: row["source"]),
    }
