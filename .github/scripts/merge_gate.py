#!/usr/bin/env python3
"""Fail-closed pull request gate for the workflows relevant to changed paths."""
from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import sys
import time
from typing import Any
from urllib.parse import urlencode
from urllib.request import Request, urlopen

SCRIPT_DIR = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPT_DIR))

from release_gate import classify_paths, required_workflows

REPOSITORY = os.environ["GITHUB_REPOSITORY"]
TOKEN = os.environ["GITHUB_TOKEN"]
EVENT_PATH = Path(os.environ["GITHUB_EVENT_PATH"])
EVENT = json.loads(EVENT_PATH.read_text(encoding="utf-8"))
HEAD_SHA = (((EVENT.get("pull_request") or {}).get("head") or {}).get("sha") or os.environ["GITHUB_SHA"])


def api(path: str) -> dict[str, Any]:
    request = Request(
        "https://api.github.com" + path,
        headers={
            "Authorization": "Bearer " + TOKEN,
            "Accept": "application/vnd.github+json",
            "X-GitHub-Api-Version": "2022-11-28",
            "User-Agent": "flint-merge-gate",
        },
    )
    with urlopen(request, timeout=30) as response:
        return json.load(response)


def changed_files() -> list[str]:
    event = json.loads(EVENT_PATH.read_text(encoding="utf-8"))
    base = ((event.get("pull_request") or {}).get("base") or {}).get("sha")
    if not base:
        base = ((event.get("merge_group") or {}).get("base_sha"))
    if not base:
        base = subprocess.run(
            ["git", "rev-parse", "HEAD^"], check=True, capture_output=True, text=True
        ).stdout.strip()
    result = subprocess.run(
        ["git", "diff", "--name-only", base, HEAD_SHA],
        check=True,
        capture_output=True,
        text=True,
    )
    return [line for line in result.stdout.splitlines() if line]


def workflow_runs() -> list[dict[str, Any]]:
    runs: list[dict[str, Any]] = []
    page = 1
    while True:
        query = urlencode(
            {
                "head_sha": HEAD_SHA,
                "event": "pull_request",
                "per_page": 100,
                "page": page,
            }
        )
        data = api(f"/repos/{REPOSITORY}/actions/runs?{query}")
        page_runs = data.get("workflow_runs") or []
        if not page_runs:
            break
        runs.extend(page_runs)
        if len(page_runs) < 100:
            break
        page += 1

    return [
        run
        for run in runs
        if run.get("head_sha") == HEAD_SHA
        and run.get("event") == "pull_request"
    ]


CHECK_NAMES = {
    "Test evidence structure": ["evidence-format"],
    "ScreenShare": ["Require all workspace shards"],
    "Android": ["Android arm64 compile", "Android Kotlin and Java tests", "Android headless UI and JNI tests"],
    "Backend": ["Static, contracts, migrations, integration, security"],
    "Integration": ["compose-validation"],
    "CodeQL – Actions, C++, Python, JVM": ["Analyze (actions)", "Analyze (c-cpp)", "Analyze (python)", "Analyze (java-kotlin)"],
}

def check_runs() -> list[dict[str, Any]]:
    data = api(f"/repos/{REPOSITORY}/commits/{HEAD_SHA}/check-runs?per_page=100")
    runs = data.get("check_runs") or []
    suites = {
        run.get("check_suite_id")
        for run in workflow_runs()
        if run.get("check_suite_id") is not None
    }
    return _filter_pull_request_check_runs(runs, suites)


def _filter_pull_request_check_runs(
    runs: list[dict[str, Any]], suite_ids: set[int]
) -> list[dict[str, Any]]:
    """Keep check runs belonging to this commit's pull_request check suites."""
    if not suite_ids:
        return []
    return [
        run
        for run in runs
        if ((run.get("check_suite") or {}).get("id") in suite_ids)
    ]


def check(required: list[str]) -> dict[str, str]:
    runs = check_runs()
    result: dict[str, str] = {}
    for workflow in required:
        names = CHECK_NAMES.get(workflow, [])
        # A check name can have multiple attempts for the same commit.  Use
        # only the newest check run for each name so a superseded failure does
        # not keep the gate red after a later attempt succeeds.  A current
        # failure or pending attempt still fails closed.
        states = []
        for name in names:
            candidates = [run for run in runs if run.get("name") == name]
            if not candidates:
                states.append("pending/missing")
                continue
            run = max(candidates, key=lambda candidate: candidate.get("id", 0))
            if run.get("status") == "completed" and run.get("conclusion") in {"success", "skipped"}:
                states.append("success")
            elif run.get("status") == "completed" and run.get("conclusion") in {"failure", "cancelled"}:
                states.append(f"failure/{run.get('conclusion')}")
            else:
                states.append(f"pending/{run.get('status')}/{run.get('conclusion')}")
        if any(state.startswith("failure/") for state in states):
            result[workflow] = next(state for state in states if state.startswith("failure/"))
        else:
            result[workflow] = "success" if all(state == "success" for state in states) else ",".join(states)
    return result

def main() -> int:
    scope = classify_paths(changed_files())
    required = required_workflows(scope)
    print(json.dumps({"scope": scope, "required": required}, sort_keys=True))
    if not required:
        print("No path-specific workflows are required")
        return 0
    deadline = time.monotonic() + 1800
    while True:
        states = check(required)
        print(json.dumps(states, sort_keys=True), flush=True)
        if all(value == "success" for value in states.values()):
            return 0
        if any(value.startswith("failure/") for value in states.values()):
            print("Required workflow failed: " + json.dumps(states, sort_keys=True), file=sys.stderr)
            return 1
        if time.monotonic() >= deadline:
            print("Timed out waiting for required workflows: " + json.dumps(states, sort_keys=True), file=sys.stderr)
            return 1
        time.sleep(10)


if __name__ == "__main__":
    raise SystemExit(main())
