#!/usr/bin/env python3
"""Identify the Windows artifact of a specific successful NoteBrace release run."""

import argparse
from datetime import datetime
import json
from os import environ
import re
from urllib.error import URLError
from urllib.request import HTTPRedirectHandler, Request, build_opener

REPO = "eprojac/NoteBrace"
WORKFLOW = ".github/workflows/release.yml"


def require(value, why):
    if not value:
        raise ValueError(why)


def same_name(actual):
    return isinstance(actual, str) and actual.casefold() == REPO.casefold()


def commit_sha(value):
    return bool(isinstance(value, str) and re.fullmatch(r"[0-9a-f]{40}", value))


def utc(value):
    require(isinstance(value, str) and value.endswith("Z"), "invalid date in release metadata")
    return datetime.fromisoformat(value.replace("Z", "+00:00"))


def verify(get, tag, run_id):
    require(re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", tag), "expected a release tag vMAJOR.MINOR.PATCH")
    require(re.fullmatch(r"[1-9][0-9]{0,19}", run_id), "invalid workflow run ID")
    repo = get("")
    require(same_name(repo.get("full_name")) and isinstance(repo.get("id"), int), "unexpected repository")
    workflow = get("/actions/workflows/release.yml")
    require(workflow.get("path") == WORKFLOW and isinstance(workflow.get("id"), int), "unexpected Release workflow")
    ref = get(f"/git/ref/tags/{tag}")
    require(ref.get("ref") == f"refs/tags/{tag}", "wrong tag ref")
    node = ref["object"]
    for _ in range(5):
        sha = node.get("sha")
        require(commit_sha(sha), "invalid object SHA")
        if node.get("type") == "commit":
            break
        require(node.get("type") == "tag", "tag does not refer to a commit")
        annotated = get(f"/git/tags/{sha}")
        require(annotated.get("sha") == sha, "wrong annotated tag object")
        node = annotated["object"]
    else:
        raise ValueError("nested annotated tag chain too deep")
    run = get(f"/actions/runs/{run_id}")
    for key in ("repository", "head_repository"):
        identity = run.get(key) or {}
        require(same_name(identity.get("full_name")) and identity.get("id") == repo["id"], "release run has another repository")
    require(
        run.get("id") == int(run_id) and run.get("path") == WORKFLOW and run.get("workflow_id") == workflow["id"]
        and run.get("event") == "push" and run.get("head_branch") == tag and run.get("head_sha") == sha
        and run.get("status") == "completed" and run.get("conclusion") == "success",
        "not a successful Release run for this tag and commit",
    )

    listing = get(f"/actions/runs/{run_id}/artifacts?per_page=100")
    entries = listing["artifacts"]
    require(len(entries) == listing.get("total_count") <= 100, "incomplete or oversized artifact listing")
    matches = [a for a in entries if a.get("name") == "packages-windows"]
    require(len(matches) == 1, "expected one packages-windows artifact")
    artifact = matches[0]
    owner = artifact.get("workflow_run") or {}
    checksum = artifact.get("digest")
    require(
        artifact.get("expired") is False and isinstance(artifact.get("id"), int)
        and utc(artifact.get("created_at")) >= utc(run.get("run_started_at"))
        and 0 < artifact.get("size_in_bytes", 0) < 256 * 1024 * 1024
        and isinstance(checksum, str) and re.fullmatch(r"sha256:[0-9a-f]{64}", checksum)
        and owner.get("id") == run["id"] and owner.get("repository_id") == repo["id"]
        and owner.get("head_repository_id") == repo["id"] and owner.get("head_sha") == sha
        and owner.get("head_branch") == tag,
        "Windows artifact does not match the trusted release",
    )
    return {
        "tag": tag, "version": tag[1:], "commit_sha": sha, "run_id": run["id"], "artifact_id": artifact["id"],
        "artifact_sha256": checksum.removeprefix("sha256:"), "artifact_size": artifact["size_in_bytes"],
    }


class NoRedirects(HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        # API verification only, with no credentials forwarded to other hosts.
        return None


def github_get(path):
    headers = {"Accept": "application/vnd.github+json", "X-GitHub-Api-Version": "2022-11-28", "User-Agent": "NoteBrace-release-provenance"}
    if token := environ.get("GH_TOKEN"):
        headers["Authorization"] = f"Bearer {token}"
    with build_opener(NoRedirects()).open(Request(f"https://api.github.com/repos/{REPO}{path}", headers=headers), timeout=30) as response:
        return json.load(response)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tag", required=True)
    parser.add_argument("--run-id", required=True)
    args = parser.parse_args()
    try:
        print(json.dumps(verify(github_get, args.tag, args.run_id), sort_keys=True))
    except (URLError, ValueError, KeyError, TypeError) as error:
        parser.exit(1, f"release-provenance: {error}\n")


if __name__ == "__main__":
    main()
