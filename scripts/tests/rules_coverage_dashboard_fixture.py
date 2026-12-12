"""Generate offline browser-test snapshots from the public audit fixture."""
import argparse
from copy import deepcopy
from pathlib import Path

from test_rules_coverage import RulesCoverageTests, coverage


def snapshots():
    test = RulesCoverageTests()
    test.setUp()
    try:
        # Keep the canonical fixture's exact artifact bindings across snapshots.
        test.pack["entries"][0]["translations"]["en"]["name"] = "Ægide dell’Atelier"
        test.pack["manifest"]["name"] = "Atlante dell’Atelier"
        test.configuration["obligations"][0]["title"] = "Vélo di guardia"
        test.configuration["obligations"][0]["reason"] = "Scheggia d’onice"
        complete_inputs(test)
        baseline = deepcopy(test.audit())
        baseline["label"] = "Atelier precedente"
        baseline["provenance"] = {"date": "2026-12-01", "commit": "a" * 40, "dirty": False}
        baseline["proofs"].append(dict(baseline["proofs"][-1], id="scope.unused-before"))
        complete = deepcopy(baseline)
        complete["label"] = "Atelier qualificato"

        test.configuration["mechanicalDenominatorKnown"] = False
        test.configuration["sourceGaps"] = [{"source": "Supplemento sintetico", "status": "unverified",
                                             "reason": "Verifica dell’archivio ancora da completare."}]
        test.configuration["obligations"][0]["mode"] = "assisted"
        requirements = test.configuration["obligations"][0]["requirements"]
        test.configuration["obligations"][0]["requirements"] = {
            **requirements, "L4": [*requirements["L4"], "scope.unused-before"],
        }
        test.proofs[-1]["archives"] = {"test.foundry@1.1.0": "f" * 64}
        representation, _ = test.represented_entity()
        current = test.audit()
        represented = next(row for row in current["entities"] if row["entry"] == representation["entry"])
        current["entities"].remove(represented)
        test.pack["entries"].pop()
        test.configuration["entityReviews"].pop()
        current["label"] = "Atelier corrente"
        current["provenance"] = {"date": "2026-12-04", "commit": "b" * 40, "dirty": True}
        expand(current, entries=202)
        current["entities"][1] = represented
        current["batchProgress"] = {"schemaVersion": 1, "scope": "source-review-queue", "assigned": 3,
                                    "accepted": 1, "partial": 1, "pending": 1,
                                    "entries": {"total": 8, "accepted": 3, "pending": 5}}

        current["historicalReviewProgress"] = {"total": 12, "complete": 3, "partial": 2, "pending": 7}

        current["historicalRegisterReconciliation"] = {
            "total": 1, "reconciled": 1, "excluded": 0, "atoms": 2,
            "resolutions": {"mapped": 1, "source-gap": 1}, "linkedQualifiedObligations": 0,
            "sourceGaps": [{"claim": "atelier.history", "behavior": "Capienza della riserva",
                            "remaining": "Verificare il limite sulla fonte."}],
        }
        linked = current["obligations"][0]["id"]
        current["legacyRegister"] = [{
            "id": "atelier.history", "mode": "interactive", "status": "reviewed",
            "reason": "Confronto con la scheda della riserva.", "linkedObligations": [linked],
            "reconciliation": {"scope": "Prima revisione della riserva.", "priorStatus": "partly-linked",
                               "historicalLinkedObligations": [], "atoms": [
                {"behavior": "Spesa della riserva", "resolution": "mapped",
                 "correspondence": "Consumo collegato.", "remaining": "", "linkedObligations": [linked]},
                {"behavior": "Capienza della riserva", "resolution": "source-gap",
                 "correspondence": "Capienza precedente.", "remaining": "Verificare il limite sulla fonte.",
                 "linkedObligations": []},
            ]},
        }]

        test.configuration["obligations"] = []
        test.configuration["sourceGaps"] = []
        test.configuration["mechanicalDenominatorKnown"] = True
        test.proofs.clear()
        entry = test.pack["entries"][0]
        entry["data"] = {}
        entry["translations"]["en"]["description"] = "Registro delle miniature dell’Atelier."
        test.configuration["entityReviews"][0].update(
            status="consultative", obligations=[], digest=coverage.entity_digest(entry))
        review = test.configuration["entityReviews"][0]
        review["artifact"] = test.artifact("illustrations.json", {
            "schemaVersion": 1, "kind": "consultative-review", "reference": [*test.release, entry["id"], entry["revision"]],
            "digest": review["digest"], "disposition": "non-operational", "screenedFamilies": [],
        })
        zero = test.audit()
        zero["label"] = "Solo consultazione"
        expanded = deepcopy(current)
        expanded["label"] = "Atelier approfondito"
        added = dict(expanded["obligations"][0], id="fixture.review-detail", level="L0",
                     mode="manual-uncovered", title="Riesame della stessa voce", requirements={}, missingProofs=[])
        expanded["obligations"].append(added)
        expanded["entities"][0]["obligations"].append(added["id"])
        expanded["scope"]["sourceGaps"][0].update(status="uncensused", reason="Serve un nuovo riesame della fonte.")
        expanded["scope"]["censusedObligations"] += 1
        expanded["scope"]["eligibleCensusedObligations"] += 1
        return [current, baseline, complete, zero, expanded]
    finally:
        test.doCleanups()


def complete_inputs(test):
    entry = test.pack["entries"][0]
    obligation = test.configuration["obligations"][0]
    source_review = test.proofs[-1]["artifact"]["path"]
    artifact = coverage.read(test.artifacts / source_review)
    artifact["entries"][0]["digest"] = coverage.entity_digest(entry)
    test.proofs[-1]["artifact"] = test.artifact(source_review, artifact)
    test.configuration.update(
        mechanicalDenominatorKnown=True, sourceGaps=[],
        sourceReviews=[{"pack": test.release[0], "version": test.release[1],
                        "sha256": "0" * 64, "status": "reviewed", "reason": "Fonte sintetica verificata."}],
        entityReviews=[{**obligation["references"][0], "digest": coverage.entity_digest(entry),
                        "status": "reviewed", "obligations": [obligation["id"]], "reason": "Voce sintetica verificata."}],
        legacyInventory=test.artifact("legacy.json", {"mechanics": []}),
    )


def expand(report, entries, obligations=1):
    """Produce a synthetic stress snapshot without changing the audit's test inputs."""
    original = report["entities"][0]
    obligation = report["obligations"][0]
    report["entities"] = [original, *[
        dict(original, entry=f"fixture.new-{number}", title=f"Runario {number:03}",
             status="unreviewed", obligations=[])
        for number in range(1, entries)
    ]]
    for number, entry in enumerate(report["entities"][1:obligations], start=1):
        id = f"synthetic.scale.{number}"
        ref = dict(obligation["references"][0], entry=entry["entry"])
        item = dict(obligation, id=id, title=f"Riesame del Runario {number:03}", references=[ref], level="L0",
                    mode="manual-uncovered", missingProofs=[], requirements={})
        report["obligations"].append(item)
        entry["obligations"] = [id]
    report["scope"].update(censusedObligations=obligations, eligibleCensusedObligations=obligations)
    report["packs"][0].update(entries=entries, structuredEntries=1, kinds={"rule": entries})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--scale", action="store_true", help="Generate two large synthetic snapshots")
    args = parser.parse_args()
    current, *history = snapshots()
    if args.scale:
        previous = deepcopy(current)
        previous["label"] = "Fotografia sintetica precedente"
        expand(previous, entries=30000, obligations=15000)
        current["label"] = "Fotografia sintetica corrente"
        expand(current, entries=42000, obligations=20000)
        history.insert(0, previous)
    args.output.write_text(coverage.dashboard(current, history), encoding="utf-8")


if __name__ == "__main__":
    main()
