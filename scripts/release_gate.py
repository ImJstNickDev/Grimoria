"""Resolve a release to the main commit that completed its milestone."""

import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path
from urllib.error import HTTPError, URLError
from urllib.parse import urlencode
from urllib.request import Request, urlopen

VERSION = re.compile(r"v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:\.(0|[1-9][0-9]*))?")
SHA = re.compile(r"[0-9a-f]{40}")
PARITY_TAG = "v0.5.11"
PARITY_AGGREGATE = "contracts/rules/coverage-v0511.aggregate.json"
SHA256 = re.compile(r"[0-9a-f]{64}")
MILESTONES = """
query($owner: String!, $repo: String!, $cursor: String) {
  repository(owner: $owner, name: $repo) {
    milestones(first: 50, after: $cursor, states: [OPEN, CLOSED]) {
      pageInfo { hasNextPage endCursor }
      nodes {
        number title
        open: issues(states: [OPEN]) { totalCount }
        closed: issues(states: [CLOSED]) { totalCount }
      }
    }
  }
}
"""
MILESTONE_ISSUES = """
query($owner: String!, $repo: String!, $number: Int!, $cursor: String) {
  repository(owner: $owner, name: $repo) {
    milestone(number: $number) {
      issues(first: 50, after: $cursor) {
        pageInfo { hasNextPage endCursor }
        nodes {
          number state stateReason
          timelineItems(last: 1, itemTypes: [CLOSED_EVENT, REOPENED_EVENT]) {
            nodes {
              __typename
              ... on ClosedEvent {
                createdAt
                closer {
                  __typename
                  ... on PullRequest {
                    number merged createdAt mergedAt baseRefName headRefName headRefOid
                    headRepository { nameWithOwner }
                    repository { nameWithOwner }
                    mergeCommit { oid }
                  }
                }
              }
            }
          }
        }
      }
    }
  }
}
"""


class GateError(Exception):
    pass


@dataclass(frozen=True)
class Candidate:
    tag: str
    sha: str
    published: bool
    milestone: int | None = None
    ci_run: int | None = None
    pr_runs: tuple[tuple[int, int], ...] = ()

    @property
    def version(self):
        return self.tag[1:]


class GitHub:
    def __init__(self, repo, token):
        self.repo = repo
        self.owner, self.name = repo.split("/", 1)
        self.api = os.environ.get("GITHUB_API_URL", "https://api.github.com")
        self.graphql_url = os.environ.get(
            "GITHUB_GRAPHQL_URL", "https://api.github.com/graphql"
        )
        self.authorization = f"Bearer {token}"
        self.headers = {
            "Accept": "application/vnd.github+json",
            "X-GitHub-Api-Version": "2022-11-28",
            "Content-Type": "application/json",
        }

    def request(self, url, *, body=None, allow_missing=False, raw=False):
        payload = json.dumps(body).encode() if body is not None else None
        headers = (
            self.headers | {"Accept": "application/octet-stream"}
            if raw
            else self.headers
        )
        request = Request(url, data=payload, headers=headers)
        # GitHub can redirect asset downloads to a pre-signed external URL.
        request.add_unredirected_header("Authorization", self.authorization)
        try:
            with urlopen(request, timeout=30) as response:
                return response.read() if raw else json.load(response)
        except HTTPError as error:
            if allow_missing and error.code == 404:
                return None
            raise GateError(f"GitHub API {error.code} per {url}") from error
        except (URLError, TimeoutError) as error:
            raise GateError(f"GitHub API irraggiungibile per {url}") from error

    def rest(self, path, *, allow_missing=False, raw=False, **query):
        url = f"{self.api}/repos/{self.repo}/{path}"
        if query:
            url += f"?{urlencode(query)}"
        return self.request(url, allow_missing=allow_missing, raw=raw)

    def rest_items(self, path, key=None, *, allow_missing=False, **query):
        page = 1
        while True:
            data = self.rest(
                path, allow_missing=allow_missing, page=page, per_page=100, **query
            )
            if data is None:
                return
            items = data if key is None else data[key]
            yield from items
            if len(items) < 100:
                return
            page += 1

    def graphql_items(self, query, section, **variables):
        cursor = None
        while True:
            data = self.request(
                self.graphql_url,
                body={
                    "query": query,
                    "variables": {
                        "owner": self.owner,
                        "repo": self.name,
                        "cursor": cursor,
                        **variables,
                    },
                },
            )
            if data.get("errors"):
                raise GateError(
                    "GitHub GraphQL non ha restituito tutte le informazioni richieste"
                )
            connection = section(data["data"]["repository"])
            yield from connection["nodes"]
            page = connection["pageInfo"]
            if not page["hasNextPage"]:
                return
            cursor = page["endCursor"]

    def milestones(self):
        return self.graphql_items(MILESTONES, lambda repo: repo["milestones"])

    def issues(self, number):
        return self.graphql_items(
            MILESTONE_ISSUES, lambda repo: repo["milestone"]["issues"], number=number
        )

    def published_release(self, tag):
        return self.rest(f"releases/tags/{tag}", allow_missing=True)

    def list_releases(self):
        return self.rest_items("releases")

    def provenance(self, release):
        matches = [
            asset
            for asset in release["assets"]
            if asset["name"] == "grimoria-provenance.json"
        ]
        if len(matches) != 1 or matches[0]["state"] != "uploaded":
            raise GateError("Manca l’allegato immutabile di provenienza della release")
        asset = matches[0]
        payload = self.rest(f"releases/assets/{int(asset['id'])}", raw=True)
        digest = "sha256:" + hashlib.sha256(payload).hexdigest()
        if len(payload) != asset["size"] or digest != asset.get("digest"):
            raise GateError(
                "Dimensione o digest GitHub dell’allegato di provenienza non corrispondenti"
            )
        return json.loads(payload)

    def tag_commit(self, tag):
        ref = self.rest(f"git/ref/tags/{tag}", allow_missing=True)
        if ref is None:
            return None
        target = ref["object"]
        seen = set()
        while (
            target["type"] == "tag"
            and SHA.fullmatch(target["sha"])
            and target["sha"] not in seen
        ):
            seen.add(target["sha"])
            target = self.rest(f"git/tags/{target['sha']}")["object"]
        if target["type"] != "commit" or not SHA.fullmatch(target["sha"]):
            raise GateError(f"Il tag {tag} deve puntare a un commit")
        return target["sha"]

    def workflow_runs(self, workflow, event, sha):
        return self.rest_items(
            f"actions/workflows/{workflow}/runs",
            "workflow_runs",
            allow_missing=True,
            event=event,
            head_sha=sha,
        )

    def workflow_jobs(self, run_id, attempt):
        return self.rest_items(f"actions/runs/{run_id}/attempts/{attempt}/jobs", "jobs")


def milestone_versions(milestones):
    versions = {}
    for milestone in milestones:
        match = VERSION.fullmatch(milestone["title"])
        if not match:
            continue
        version = tuple(int(part or "0") for part in match.groups())
        tag = "v" + ".".join(map(str, version))
        if version in versions:
            raise GateError(f"Più milestone corrispondono al tag {tag}")
        versions[version] = (tag, milestone)
    return [versions[version] for version in sorted(versions)]


def closing_pr(issue, repository, history):
    if issue["state"] != "CLOSED" or issue["stateReason"] != "COMPLETED":
        return None
    events = issue["timelineItems"]["nodes"]
    if not events or events[-1]["__typename"] != "ClosedEvent":
        return None
    closure = events[-1]
    pr = closure["closer"]
    if not pr or pr["__typename"] != "PullRequest" or not pr["merged"]:
        return None
    if (
        pr["repository"]["nameWithOwner"].casefold() != repository.casefold()
        or pr["baseRefName"] != "main"
        or pr["mergedAt"] > closure["createdAt"]
        or not SHA.fullmatch(pr["headRefOid"])
        or (pr["mergeCommit"] or {}).get("oid") not in history
    ):
        return None
    return pr


def successful_job(github, runs, job_name, sha):
    latest = max(runs, key=lambda run: run["id"], default=None)
    if (
        not latest
        or latest["status"] != "completed"
        or latest["conclusion"] != "success"
    ):
        return None
    jobs = github.workflow_jobs(latest["id"], latest["run_attempt"])
    for job in jobs:
        if (
            job["name"] == job_name
            and job["head_sha"] == sha
            and job["status"] == "completed"
            and job["conclusion"] == "success"
        ):
            return latest["id"]
    return None


def contract_run(github, pr):
    sha = pr["headRefOid"]
    source_repo = (pr["headRepository"] or {}).get("nameWithOwner")
    runs = (
        run
        for run in github.workflow_runs("pr-contract.yml", "pull_request", sha)
        if run["event"] == "pull_request"
        and run["head_sha"] == sha
        and run["head_branch"] == pr["headRefName"]
        and pr["createdAt"] <= run["created_at"] <= pr["mergedAt"]
        and (
            source_repo is None
            or (run["head_repository"] or {}).get("full_name", "").casefold()
            == source_repo.casefold()
        )
        # GitHub can omit pull_requests after the PR has been merged.
        and (
            not run["pull_requests"]
            or any(pull["number"] == pr["number"] for pull in run["pull_requests"])
        )
    )
    return successful_job(github, runs, "Contratto PR", sha)


def foundations_run(github, sha):
    runs = (
        run
        for run in github.workflow_runs("ci.yml", "push", sha)
        if run["event"] == "push"
        and run["head_branch"] == "main"
        and run["head_sha"] == sha
        and (run["head_repository"] or {}).get("full_name", "").casefold()
        == github.repo.casefold()
    )
    return successful_job(github, runs, "Fondamenta", sha)


def published_commit(github, tag, history):
    release = github.published_release(tag)
    if release is None or release["draft"]:
        return None
    if (
        release["tag_name"] != tag
        or release["prerelease"]
        or release.get("immutable") is not True
    ):
        raise GateError(f"La release pubblicata {tag} deve essere stabile e immutabile")
    manifest = github.provenance(release)
    sha = github.tag_commit(tag)
    if (
        sha not in history
        or manifest["revision"] != sha
        or manifest["version"] != tag[1:]
    ):
        raise GateError(
            f"Tag e provenienza della release {tag} devono identificare lo stesso SHA su main"
        )
    return sha


def require_latest_ancestry(github, tag, sha, history):
    stable = []
    for release in github.list_releases():
        other_tag = release["tag_name"]
        match = VERSION.fullmatch(other_tag)
        if (
            other_tag != tag and match and match.group(3) is not None
            and not release["draft"] and not release["prerelease"]
        ):
            stable.append((tuple(map(int, match.groups())), other_tag))
    if not stable:
        return

    latest_version, latest_tag = max(stable)
    if latest_version > tuple(map(int, tag[1:].split("."))):
        return  # This candidate cannot become latest.

    base = published_commit(github, latest_tag, history)
    if base is None:
        raise GateError(f"La release stabile {latest_tag} non è più verificabile")
    if history[sha] > history[base]:
        raise GateError(
            f"Il candidato {tag} su {sha} precede la release stabile {latest_tag} su {base}. "
            "Integrare su main una PR della milestone che includa il commit già pubblicato."
        )


def milestone_pulls(github, issues, history):
    pulls = {}
    for issue in issues:
        pr = closing_pr(issue, github.repo, history)
        if pr is None:
            print(
                f"L’issue #{issue['number']} non ha una chiusura verificabile via PR su main."
            )
            return None
        pulls[pr["number"]] = pr
    return pulls


def read_candidate_coverage(sha):
    try:
        return subprocess.check_output(
            ["git", "show", f"{sha}:{PARITY_AGGREGATE}"],
            stderr=subprocess.DEVNULL,
        )
    except subprocess.CalledProcessError:
        raise GateError(f"Manca l’aggregato di parità nel candidato {sha}") from None


def coverage_counts(values, names):
    counts = [values[name] for name in names]
    if any(type(value) is not int or value < 0 for value in counts):
        raise GateError("L’aggregato di parità richiede conteggi interi non negativi")
    return counts


def require_complete_coverage(aggregate):
    scope = aggregate["scope"]
    denominator = scope["mechanicalDenominator"]
    if type(denominator) is not int or denominator <= 0:
        raise GateError("La parità richiede un denominatore meccanico verificato e positivo")
    censused, eligible, qualified, uncensused, unverified = coverage_counts(scope, (
        "censusedObligations", "eligibleCensusedObligations", "eligibleL4", "uncensused", "unverified",
    ))
    if uncensused or unverified:
        raise GateError("Il censimento contiene fonti da esaminare o verificare")
    packs, releases, entries = coverage_counts(aggregate["inventory"], ("packs", "releases", "entries"))
    reviewed, consultative, unreviewed, stale = coverage_counts(aggregate["entityReviews"], (
        "reviewed", "consultative", "unreviewed", "stale",
    ))
    if packs != 14 or releases != packs or not entries or reviewed + consultative != entries or unreviewed or stale:
        raise GateError("Il censimento richiede 14 archivi e il riesame corrente di tutte le voci")
    original, complete, partial, pending = coverage_counts(aggregate["historicalReviewProgress"], (
        "total", "complete", "partial", "pending",
    ))
    # The 5,746 operational Z8 reviews originally attested only Magic & Conditions.
    if original != 5746 or complete != original or partial or pending:
        raise GateError("La parità richiede il riesame trasversale delle 5.746 revisioni operative Z8")
    legacy_reviewed, partial, unresolved, excluded = coverage_counts(aggregate["legacyRegister"], (
        "reviewed", "partly-linked", "unreconciled", "out-of-scope",
    ))
    if legacy_reviewed + excluded != 51 or partial or unresolved:
        raise GateError("Il raccordo delle 51 voci storiche è incompleto")
    findings = aggregate["historicalRegisterReconciliation"]
    total, reconciled, ignored, atoms = coverage_counts(findings, ("total", "reconciled", "excluded", "atoms"))
    if (reconciled, ignored, total) != (legacy_reviewed, excluded, legacy_reviewed + excluded):
        raise GateError("Le decisioni dettagliate non corrispondono alle 51 righe del registro storico")
    resolutions = findings["resolutions"]
    if not isinstance(resolutions, dict) or set(resolutions) - {"mapped", "workflow", "source-gap", "runtime-gap", "regression"}:
        raise GateError("Il raccordo storico contiene un esito sconosciuto")
    if atoms < total or sum(coverage_counts(resolutions, resolutions)) != atoms:
        raise GateError("Il numero di riscontri storici differisce dal totale dichiarato")
    if any(resolutions.get(key, 0) for key in ("source-gap", "runtime-gap", "regression")):
        raise GateError("Il raccordo storico contiene lacune di fonte, di esecuzione o regressioni")
    modes = aggregate["modes"]
    mode_counts = coverage_counts(modes, (
        "automatic", "interactive", "assisted", "manual-uncovered", "not-applicable",
    ))
    if modes["manual-uncovered"]:
        raise GateError("L’aggregato contiene obblighi manual-uncovered")
    levels = aggregate["levels"]
    level_counts = coverage_counts(levels, ("L0", "L1", "L2", "L3", "L4"))
    if (eligible != denominator or qualified != eligible or censused - modes["not-applicable"] != eligible
            or sum(mode_counts) != censused or sum(level_counts) != censused or not qualified <= levels["L4"] <= censused):
        raise GateError("La parità richiede L4 per ogni obbligo applicabile e conteggi coerenti")
    missing, = coverage_counts(aggregate, ("missingProofObligations",))
    backlog = aggregate["backlog"]
    residual = coverage_counts(backlog, ("dependency", "integration", "legacyUnreconciled",
                                         "platform", "qualification", "regression"))
    residual += coverage_counts(backlog["content"], (
        "acquisition", "activation", "conditions", "durations", "modifiers", "movement", "resources", "rolls",
    ))
    if missing or any(residual):
        raise GateError("L’aggregato contiene prove mancanti, regressioni o obblighi residui")


def require_parity(tag, sha, attestation):
    if tag != PARITY_TAG:
        return
    if not attestation:
        raise GateError("Manca l’attestazione di parità v0.5.11 nelle impostazioni di pubblicazione")
    try:
        approval = json.loads(attestation)
        if (type(approval["schemaVersion"]) is not int or approval["schemaVersion"] != 1
                or approval["tag"] != tag or approval["candidateSha"] != sha):
            raise GateError("L’attestazione di parità deve identificare il candidato esatto v0.5.11")
        payload = read_candidate_coverage(sha)
        aggregate_digest = hashlib.sha256(payload).hexdigest()
        if approval["aggregateSha256"] != aggregate_digest:
            raise GateError("Il digest dell’aggregato nel candidato differisce dall’attestazione di parità")
        aggregate = json.loads(payload)
        if type(aggregate["schemaVersion"]) is not int or aggregate["schemaVersion"] != 1:
            raise GateError("Il formato dell’aggregato di parità è sconosciuto")
        require_complete_coverage(aggregate)
        audit, qualification = approval["audit"], approval["qualification"]
        lock = aggregate["lockSha256"]
        digests = (lock, qualification["binarySha256"], qualification["evidenceSha256"], audit["reportSha256"])
        if any(not SHA256.fullmatch(digest) for digest in digests):
            raise GateError("L’attestazione di parità richiede i digest SHA-256 del lock, del binario e delle prove")
        if lock != approval["lockSha256"] or lock != audit["lockSha256"] or lock != qualification["lockSha256"]:
            raise GateError("La qualifica e l’audit devono riferirsi al lock esatto dell’aggregato")
        if (qualification["candidateSha"] != sha or audit["candidateSha"] != sha
                or audit["evidenceSha256"] != qualification["evidenceSha256"]
                or audit["reportSha256"] != audit["replaySha256"]):
            raise GateError("La qualifica deve identificare lo SHA candidato e coincidere con l’audit riprodotto")
    except (KeyError, TypeError, ValueError):
        raise GateError("L’aggregato o l’attestazione di parità sono incompleti o malformati") from None
    print(f"{tag} · aggregato {aggregate_digest} · lock {lock} · audit {audit['reportSha256']} · "
          f"evidenze {qualification['evidenceSha256']}")


def select_candidate(
    github, first_parent, *, resume_tag=None, expected_tag=None, expected_sha=None,
    parity_attestation="",
):
    history = {sha: position for position, sha in enumerate(first_parent)}
    if resume_tag and (sha := published_commit(github, resume_tag, history)):
        if expected_sha and sha != expected_sha:
            raise GateError(
                f"Il tag {resume_tag} è già pubblicato su {sha}, atteso {expected_sha}"
            )
        require_latest_ancestry(github, resume_tag, sha, history)
        require_parity(resume_tag, sha, parity_attestation)
        return Candidate(resume_tag, sha, published=True)

    for tag, milestone in milestone_versions(github.milestones()):
        if (resume_tag and tag != resume_tag) or (expected_tag and tag != expected_tag):
            continue
        number = milestone["number"]
        closed = milestone["closed"]["totalCount"]
        if not closed or milestone["open"]["totalCount"]:
            print(
                f"{tag}: servono tutte le issue completate e almeno una issue in milestone."
            )
            continue
        if sha := published_commit(github, tag, history):
            print(f"{tag}: release già pubblicata sullo SHA {sha}.")
            continue
        issues = list(github.issues(number))
        if (
            len(issues) != closed
            or len({issue["number"] for issue in issues}) != closed
        ):
            print(f"{tag}: elenco delle issue cambiato o incompleto.")
            continue
        pulls = milestone_pulls(github, issues, history)
        if not pulls:
            continue
        sha = min(
            (pr["mergeCommit"]["oid"] for pr in pulls.values()), key=history.__getitem__
        )
        if expected_sha and sha != expected_sha:
            print(f"{tag}: lo SHA candidato è cambiato durante le build (da {expected_sha} a {sha}).")
            continue
        existing_tag = github.tag_commit(tag)
        if existing_tag and existing_tag != sha:
            raise GateError(
                f"Il tag {tag} è già associato a {existing_tag}, candidato {sha}"
            )
        ci_run = foundations_run(github, sha)
        if ci_run is None:
            print(f"{tag}: in attesa di Fondamenta sul push main di {sha}.")
            continue
        checks = []
        for pr_number, pr in sorted(pulls.items()):
            run = contract_run(github, pr)
            if run is None:
                print(f"{tag}: in attesa di Contratto PR sulla PR #{pr_number}.")
                break
            checks.append((pr_number, run))
        else:
            require_latest_ancestry(github, tag, sha, history)
            require_parity(tag, sha, parity_attestation)
            return Candidate(tag, sha, False, number, ci_run, tuple(checks))
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--resume-tag", default="")
    parser.add_argument("--expected-tag", default="")
    parser.add_argument("--expected-sha", default="")
    args = parser.parse_args()
    for value in (args.resume_tag, args.expected_tag):
        if value and (
            not (match := VERSION.fullmatch(value)) or match.group(3) is None
        ):
            parser.error("È richiesto un tag stabile completo come v0.1.0")
    if bool(args.expected_tag) != bool(args.expected_sha) or (
        args.expected_sha and not SHA.fullmatch(args.expected_sha)
    ):
        parser.error("La riverifica richiede sia il tag sia lo SHA completo")
    if args.resume_tag and args.expected_tag and args.resume_tag != args.expected_tag:
        parser.error("Il tag da riprendere deve coincidere con il tag atteso")
    try:
        first_parent = subprocess.check_output(
            ["git", "rev-list", "--first-parent", "HEAD"], text=True
        ).splitlines()
        github = GitHub(os.environ["GITHUB_REPOSITORY"], os.environ["GH_TOKEN"])
        candidate = select_candidate(
            github, first_parent, parity_attestation=os.environ.get("GRIMORIA_V0511_PARITY", ""), **vars(args)
        )
    except (
        GateError,
        KeyError,
        TypeError,
        ValueError,
        subprocess.CalledProcessError,
    ) as error:
        print(f"Verifica release interrotta: {error}", file=sys.stderr)
        return 1
    if not candidate:
        print("Nessun candidato per la release.")
        return 1 if args.resume_tag or args.expected_tag else 0
    repo_url = (
        f"{os.environ.get('GITHUB_SERVER_URL', 'https://github.com')}/{github.repo}"
    )
    if candidate.published:
        summary = f"Ripresa della release immutabile {candidate.tag}: {candidate.sha}\n"
    else:
        summary = (
            f"{candidate.tag}: {candidate.sha} · {repo_url}/milestone/{candidate.milestone}\n"
            f"Fondamenta: {repo_url}/actions/runs/{candidate.ci_run}\n"
            + "".join(
                f"Contratto PR #{pr}: {repo_url}/actions/runs/{run}\n"
                for pr, run in candidate.pr_runs
            )
        )
    print(summary, end="")
    if path := os.environ.get("GITHUB_OUTPUT"):
        with Path(path).open("a") as output:
            output.write(
                f"tag={candidate.tag}\nsha={candidate.sha}\nversion={candidate.version}\n"
                f"published={str(candidate.published).lower()}\n"
            )
    if path := os.environ.get("GITHUB_STEP_SUMMARY"):
        with Path(path).open("a") as output:
            output.write(summary)
    return 0


if __name__ == "__main__":
    sys.exit(main())
