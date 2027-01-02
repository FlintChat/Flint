#!/usr/bin/env python3
"""Resolve exact-SHA Sonar coverage artifacts without serial workflow waits.

Each workflow is still required to finish successfully before its artifact is
used. The resolver only removes the accidental sequential delay while keeping
the existing exact-SHA and unexpired-artifact checks.
"""

from __future__ import annotations

import json
import os
import re
import sys
import time
from http.client import HTTPException
from urllib.error import URLError
from urllib.request import Request, urlopen


ARTIFACTS = {
    "backend": ("Backend", "backend-verification-"),
    "android": ("Android", "sonar-coverage-android"),
    "screenshare": ("ScreenShare", "sonar-coverage-screenshare"),
}


def required_producers() -> set[str]:
    return {
        key
        for key in ARTIFACTS
        if os.environ.get(f"{key.upper()}_REQUIRED", "false").lower() == "true"
    }


def api(url: str, token: str) -> dict:
    request = Request(
        url,
        headers={
            "Authorization": f"Bearer {token}",
            "Accept": "application/vnd.github+json",
            "X-GitHub-Api-Version": "2022-11-28",
            "User-Agent": "flint-sonarqube-coverage-resolver",
        },
    )
    with urlopen(request, timeout=30) as response:
        return json.load(response)


def run_order(run: dict) -> tuple[str, int, int]:
    return (run.get("created_at") or run.get("run_started_at") or "", run["id"], run.get("run_attempt", 1))


def latest_run(runs: list[dict], workflow: str) -> dict | None:
    matches = [
        run for run in runs
        if run.get("name") == workflow
        and run.get("head_sha") == os.environ["ANALYSIS_SHA"]
    ]
    return max(matches, key=run_order, default=None)


def completed_runs(
    runs: list[dict], required: set[str], seen: dict, discovery_expired: bool
) -> dict[str, dict] | None:
    """None means poll again; an empty dict means no usable set."""
    ready = {}
    for key, (workflow, _) in ARTIFACTS.items():
        if key not in required:
            continue
        run = latest_run(runs, workflow)
        if run is None:
            if key not in seen and discovery_expired:
                print(f"{workflow} was not discovered for this revision.")
                return {}
            continue
        order = run_order(run)
        if key in seen and order < seen[key]:
            continue
        seen[key] = order
        if run.get("status") == "completed":
            ready[key] = run

    # A failed job can be rerun while a slower producer is still running.
    if len(ready) != len(required):
        return None
    failed = [ARTIFACTS[key][0] for key, run in ready.items() if run.get("conclusion") != "success"]
    if failed:
        print(f"Unsuccessful coverage producers: {', '.join(failed)}.")
        return {}
    return ready


def matching_artifact(artifacts: list[dict], prefix: str, run: dict) -> tuple[int, dict | None]:
    # Failed-jobs reruns can keep a successful upload from an earlier attempt.
    run_id = int(run["id"])
    name = re.compile(rf"{re.escape(prefix.rstrip('-'))}-{run_id}(?:-([1-9][0-9]*))?")
    candidates = []
    for item in artifacts:
        owner = item.get("workflow_run", {})
        match = name.fullmatch(item.get("name", ""))
        if (
            item.get("expired") is False
            and match
            and isinstance(owner, dict)
            and owner.get("id", run_id) == run_id
            and owner.get("head_sha", run["head_sha"]) == run["head_sha"]
        ):
            candidates.append((int(match[1] or 1), item))
    return max(candidates, key=lambda pair: (pair[0], pair[1].get("created_at", "")), default=(0, None))


def collect_artifacts(
    base: str, token: str, ready: dict[str, dict], seen: dict, deadlines: dict, grace: int
) -> dict[str, str] | None:
    """Retry a lagging artifact index, never expose a partial snapshot."""
    resolved = {}
    for key, run in ready.items():
        workflow, prefix = ARTIFACTS[key]
        items = api(f"{base}/actions/runs/{run['id']}/artifacts?per_page=100", token)["artifacts"]
        attempt, artifact = matching_artifact(items, prefix, run)
        if "run_attempt" in run and attempt > run["run_attempt"]:
            # The index has already advanced to a rerun. Do not select any
            # upload until the runs endpoint confirms its actual outcome.
            seen[key] = (*run_order(run)[:2], attempt)
            return None
        if artifact is None:
            now = time.monotonic()
            until = deadlines.setdefault(run_order(run), now + grace)
            if now >= until:
                print(f"{workflow} completed but its coverage artifact is unavailable.")
                return {}
            return None
        resolved[f"{key}_run_id"] = str(run["id"])
        resolved[f"{key}_artifact_name"] = artifact["name"]
    return resolved


def write_outputs(resolved: dict[str, str]) -> None:
    lines = "".join(f"{key}={value}\n" for key, value in resolved.items())
    print(lines, end="")
    output = os.environ.get("GITHUB_OUTPUT")
    if output:
        with open(output, "a", encoding="utf-8") as stream:
            stream.write(lines)


def resolve(
    *,
    deadline_seconds: int = 2100,
    discovery_grace_seconds: int = 60,
    sleep_fn=time.sleep,
) -> dict[str, str]:
    required = required_producers()
    if not required:
        return {}
    token = os.environ.get("GH_TOKEN", "")
    if not token:
        print("GitHub token unavailable. Cannot resolve coverage artifacts.", file=sys.stderr)
        return {}
    repository = os.environ["GITHUB_REPOSITORY"]
    sha = os.environ["ANALYSIS_SHA"]
    base = f"https://api.github.com/repos/{repository}"
    started = time.monotonic()
    deadline = started + deadline_seconds
    discovery_deadline = None
    # Once discovered, a producer cannot become optional if the API briefly
    # returns a partial list. Never regress to an older run or attempt.
    seen = {}
    artifact_deadlines = {}
    now = started
    while now < deadline:
        try:
            runs = api(f"{base}/actions/runs?head_sha={sha}&per_page=100", token)["workflow_runs"]
            if discovery_deadline is None:
                discovery_deadline = now + discovery_grace_seconds
            ready = completed_runs(runs, required, seen, now >= discovery_deadline)
            if ready is not None:
                result = collect_artifacts(base, token, ready, seen, artifact_deadlines, discovery_grace_seconds)
                if result is not None:
                    if time.monotonic() >= deadline:
                        break
                    if result:
                        write_outputs(result)
                    return result
        except (HTTPException, URLError, ConnectionError, TimeoutError, KeyError, json.JSONDecodeError) as error:
            print(f"Coverage artifact lookup failed: {type(error).__name__}. Retrying within the bounded deadline.")
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            break
        sleep_fn(min(15, remaining))
        now = time.monotonic()

    print("Exact-SHA coverage artifact lookup reached its bounded deadline.")
    return {}


def main() -> int:
    required = required_producers()
    try:
        resolved = resolve()
    except Exception as error:
        print(f"Coverage resolver failed: {type(error).__name__}", file=sys.stderr)
        return 1
    missing = [
        workflow for key, (workflow, _) in ARTIFACTS.items()
        if key in required and not (resolved.get(f"{key}_run_id") and resolved.get(f"{key}_artifact_name"))
    ]
    if missing:
        print(f"No verified exact-SHA outputs for: {', '.join(missing)}.", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
