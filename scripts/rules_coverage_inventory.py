"""Reconcile reviewed coverage with every entity in the exact campaign snapshot."""

from collections import Counter, defaultdict
from hashlib import sha256
import json
import re

from rules_coverage_evidence import consultative_review, legacy_register_matches, represented_source_review

FAMILIES = {
    "activation": ({"trigger", "economy", "activation", "activations", "declarativeRules"}, r"\b(?:bonus action|reaction|activate[ds]?)\b"),
    "resources": ({"charges", "resource", "resources", "cost", "costs", "recharge"}, r"\b(?:charges?|spell slots?|expend|recover|recharge)\b"),
    "conditions": ({"condition", "conditions", "prerequisites", "attunementRequirement", "restriction", "restrictions", "predicates", "requires"}, r"\b(?:condition|while wearing|must be|requires|incapacitated|attunement)\b"),
    "movement": ({"movement", "range", "targets", "teleport", "area"}, r"\b(?:teleport\w*|speed|move[ds]?|within [0-9]+ feet)\b"),
    "rolls": ({"dice", "save", "savingThrow", "attack", "check"}, r"\b(?:saving throw|ability check|attack roll|roll a)\b"),
    "modifiers": ({"armorClass", "defenses", "modifiers", "apply", "applyEffects", "damage", "stat"}, r"\b(?:resistance|vulnerability|armor class|hit points|immunity)\b"),
    "durations": ({"duration", "anchor", "concentration", "expires"}, r"\b(?:minutes?|end of (?:its|your|the) turn|concentration|short rest|long rest)\b"),
    "acquisition": ({"choices", "grants", "parents", "levels", "preparation", "classProgression", "restChoice"}, r"\b(?:you learn|choose|prepared|proficiency|at [0-9]+(?:st|nd|rd|th) level)\b"),
}
FAMILIES = {family: (fields, re.compile(pattern, re.IGNORECASE)) for family, (fields, pattern) in FAMILIES.items()}


def entity_digest(entry):
    return sha256(json.dumps(entry, ensure_ascii=False, sort_keys=True, separators=(",", ":"), allow_nan=False).encode()).hexdigest()


def ref_key(row):
    return row["pack"], row["version"], row["entry"], row["revision"]


def obligation_digest(row):
    return entity_digest({key: value for key, value in row.items() if key not in {"level", "missingProofs"}})


def keyed(rows, key):
    result = {key(row): row for row in rows}
    if len(rows) != len(result):
        raise ValueError("An inventory review or registered obligation was repeated")
    return result


def nested_fields(node):
    if isinstance(node, dict):
        yield from node
        for value in node.values():
            yield from nested_fields(value)
    elif isinstance(node, list):
        for value in node:
            yield from nested_fields(value)


def declared_shapes(data):
    rules = data.get("rules", {})
    if not isinstance(rules, dict):
        return []
    trigger = rules.get("trigger")
    contributions = rules.get("contributions", [])
    shapes = {f"trigger.{trigger}"} if isinstance(trigger, str) else set()
    shapes.update(f"operation.{row['operation']}" for row in contributions
                  if isinstance(row, dict) and isinstance(row.get("operation"), str))
    return sorted(shapes)


def classify(entry):
    english = entry.get("translations", {}).get("en", {})
    title = english.get("name", entry["id"])
    text = title + "\n" + english.get("description", "")
    keys = set(nested_fields(entry["data"]))
    markers = {family: "structured" if keys & fields else "textual"
               for family, (fields, pattern) in FAMILIES.items() if keys & fields or pattern.search(text)}
    return title, markers


def reconcile_representations(packs, candidates, entities, linked, obligations, artifact_root):
    by_reference = {ref_key(row): row for row in entities}
    canonical = {key for key, row in by_reference.items() if row["status"] == "reviewed" and linked[key]}
    rejected = set()
    for key, review in candidates.items():
        entity = by_reference[key]
        representations = review["representedBy"]
        try:
            by_obligation = keyed(representations, lambda row: row["obligation"])
            sound = bool(by_obligation) and not by_obligation.keys() & linked[key]
            for obligation_id, row in by_obligation.items():
                source = ref_key(row["reference"])
                sound &= (set(row) == {"obligation", "reference", "digest", "archiveSha256", "obligationDigest"}
                          and set(row["reference"]) == {"pack", "version", "entry", "revision"}
                          and source != key and type(source[3]) is int and source in canonical
                          and obligation_id in linked[source]
                          and row["digest"] == by_reference[source]["digest"]
                          and row["archiveSha256"] == packs[source[:2]]["sha256"]
                          and row["obligationDigest"] == obligation_digest(obligations[obligation_id]))
            sound &= represented_source_review(review.get("artifact"), artifact_root, key, entity["digest"],
                                               packs[key[:2]]["sha256"], representations)
        except (KeyError, TypeError, ValueError):
            sound = False
        if sound:
            entity["representedBy"] = [by_obligation[oid] for oid in sorted(by_obligation)]
        else:
            rejected.add(key)
    # A canonical owner may itself have a separate representation in its review.
    # An invalid review cannot serve as a canonical owner for any other review.
    remaining = set(candidates) - rejected
    while rejected:
        for key in rejected:
            by_reference[key]["status"] = "stale"
            by_reference[key].pop("representedBy", None)
        rejected = {key for key in remaining if any(ref_key(row["reference"]) in rejected
                                                   for row in by_reference[key]["representedBy"])}
        remaining -= rejected


def reconcile(packs, configuration, obligations, artifact_root):
    source_reviews = keyed(configuration.get("sourceReviews", []), lambda row: (row["pack"], row["version"]))
    entity_reviews = keyed(configuration.get("entityReviews", []), lambda row: ref_key(row)[:3])
    linked = defaultdict(set)
    by_id = {row["id"]: row for row in obligations}
    for obligation in obligations:
        for ref in obligation["references"]:
            linked[ref_key(ref)].add(obligation["id"])
    sources, entities, representations = [], [], {}
    for (pack_id, version), pack in sorted(packs.items()):
        source = source_reviews.pop((pack_id, version), None)
        status = "unreviewed" if source is None else source["status"] if source["sha256"] == pack["sha256"] else "stale"
        if source and source["status"] not in ("inventory-only", "reviewed"):
            raise ValueError(f"Invalid source review state: {pack_id}")
        sources.append({"pack": pack_id, "version": version, "sha256": pack["sha256"], "status": status,
                        "reason": source["reason"] if source else ""})
        editions = {record["id"]: record["edition"] for record in pack["manifest"].get("sources", [])}
        for entry in sorted(pack["entries"], key=lambda row: row["id"]):
            key = pack_id, version, entry["id"], entry["revision"]
            review = entity_reviews.pop(key[:3], None)
            title, markers = classify(entry)
            fingerprint = entity_digest(entry)
            obligations_for_entry = linked[key]
            status, reason = "unreviewed", ""
            if review:
                status, reason = review["status"], review["reason"]
                claimed = set(review["obligations"])
                if status not in ("reviewed", "consultative") or not reason.strip():
                    raise ValueError(f"Invalid entity review: {key}")
                needs_certificate = bool(markers) or "artifact" in review or configuration["mechanicalDenominatorKnown"]
                if (ref_key(review) != key or review["digest"] != fingerprint or claimed != obligations_for_entry
                        or (status == "reviewed") != bool(claimed or review.get("representedBy"))
                        or ("representedBy" in review and (status != "reviewed" or not review["representedBy"]))
                        or (status == "consultative" and needs_certificate and not consultative_review(
                            review.get("artifact"), artifact_root, key, fingerprint, markers))):
                    status = "stale"
                if status == "reviewed" and "representedBy" in review:
                    representations[key] = review
            entities.append({"pack": pack_id, "version": version, "entry": entry["id"], "revision": entry["revision"],
                             "digest": fingerprint, "status": status, "kind": entry["kind"], "title": title,
                             "edition": editions.get(entry.get("source"), ""), "families": markers,
                             "declaredShapes": declared_shapes(entry["data"]),
                             "obligations": sorted(obligations_for_entry), "reason": reason})
    if representations:
        reconcile_representations(packs, representations, entities, linked, by_id, artifact_root)

    legacy = sorted(configuration.get("legacyRegister", []), key=lambda row: row["id"])
    keyed(legacy, lambda row: row["id"])
    for row in legacy:
        if set(row["linkedObligations"]) - by_id.keys() or row["status"] not in ("reviewed", "partly-linked", "unreconciled", "out-of-scope"):
            raise ValueError(f"Invalid historical reconciliation: {row['id']}")
        if row["status"] == "reviewed" and not row["linkedObligations"]:
            raise ValueError(f"A reviewed historical obligation needs a corresponding obligation: {row['id']}")
        if row["status"] == "out-of-scope" and not row.get("reason", "").strip():
            raise ValueError(f"A historical scope exclusion needs a reason: {row['id']}")
    statuses = Counter(row["status"] for row in entities)
    fully_reconciled = bool(sources) and all(row["status"] == "reviewed" for row in sources)
    fully_reconciled &= bool(entities) and not (statuses["unreviewed"] or statuses["stale"])
    fully_reconciled &= legacy_register_matches(configuration.get("legacyInventory"), artifact_root, legacy)
    fully_reconciled &= all(row["status"] in ("reviewed", "out-of-scope") for row in legacy)
    fully_reconciled &= not (source_reviews or entity_reviews or configuration["sourceGaps"])
    backlog = gaps_for(entities, obligations, legacy, configuration["sourceGaps"], source_reviews, entity_reviews)
    return {"sourceReviews": sources, "entities": entities, "legacyRegister": legacy,
            "backlog": backlog, "reconciled": fully_reconciled}


def gaps_for(entities, obligations, legacy, sources, stale_sources, stale_entities):
    screen = Counter(family for row in entities if row["status"] not in ("reviewed", "consultative")
                     for family in row["families"])
    return {
        "content": {family: screen[family] for family in FAMILIES},
        "platform": sum(row["mode"] == "manual-uncovered" and any(
            name.startswith(("visibility.", "permission.", "reference.")) for name in row["primitives"])
            for row in obligations),
        "integration": sum(row["level"] in ("L0", "L1") and row["mode"] != "not-applicable" for row in obligations),
        "dependency": len(sources) + len(stale_sources),
        "qualification": sum(row["level"] in ("L2", "L3") and row["mode"] != "not-applicable" for row in obligations),
        "regression": len(stale_entities) + sum(row["status"] == "stale" for row in entities)
                      + sum(bool(row["missingProofs"]) for row in obligations),
        "legacyUnreconciled": sum(row["status"] in ("unreconciled", "partly-linked") for row in legacy),
    }
