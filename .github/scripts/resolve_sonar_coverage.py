#!/usr/bin/env python3
"""Resolve exact-SHA Sonar coverage artifacts without serial workflow waits.

Each workflow is still required to finish successfully before its artifact is
used. The resolver only removes the accidental sequential delay while keeping
the existing exact-SHA and unexpired-artifact checks.
"""

from __future__ import annotations

import json
import os
import sys
import time
from urllib.error import HTTPError, URLError
from urllib.request import Request, urlopen


ARTIFACTS = {
    "backend": ("Backend", "backend-verification-"),
    "android": ("Android", "sonar-coverage-android"),
    "screenshare": ("ScreenShare", "sonar-coverage-screenshare"),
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


def latest_run(runs: list[dict], workflow: str) -> dict | None:
    matches = [
        run for run in runs
        if run.get("name") == workflow
        and run.get("head_sha") == os.environ["ANALYSIS_SHA"]
    ]
    return max(matches, key=lambda run: run.get("run_started_at", ""), default=None)


def resolve(
    *,
    deadline_seconds: int = 2100,
    discovery_grace_seconds: int = 60,
    sleep_fn=time.sleep,
) -> dict[str, str]:
    token = os.environ.get("GH_TOKEN", "")
    repository = os.environ["GITHUB_REPOSITORY"]
    sha = os.environ["ANALYSIS_SHA"]
    if not token:
        print("GitHub token unavailable. SonarQube will report coverage as unavailable.")
        return {}

    base = f"https://api.github.com/repos/{repository}"
    configured = os.environ.get("REQUIRED_COVERAGE_PRODUCERS", "backend,android,screenshare")
    required = {item.strip() for item in configured.split(",") if item.strip()}
    started = time.monotonic()
    deadline = started + deadline_seconds
    discovery_deadline = started + discovery_grace_seconds
    while time.monotonic() < deadline:
        try:
            runs = api(f"{base}/actions/runs?head_sha={sha}&per_page=100", token).get(
                "workflow_runs", []
            )
            resolved: dict[str, str] = {}
            pending = False
            for key, (workflow, prefix) in ARTIFACTS.items():
                if key not in required:
                    continue
                run = latest_run(runs, workflow)
                if run is None:
                    pending = pending or time.monotonic() < discovery_deadline
                    continue
                if run.get("status") != "completed":
                    pending = True
                    continue
                if run.get("conclusion") != "success":
                    print(f"{workflow} run {run.get('id')} concluded {run.get('conclusion')}.")
                    continue
                artifacts = api(
                    f"{base}/actions/runs/{run['id']}/artifacts?per_page=100", token
                ).get("artifacts", [])
                candidates = [
                    artifact for artifact in artifacts
                    if not artifact.get("expired")
                    and str(artifact.get("name", "")).startswith(prefix)
                ]
                if not candidates:
                    return {}
                artifact = max(candidates, key=lambda item: item.get("created_at", ""))
                resolved[f"{key}_run_id"] = str(run["id"])
                resolved[f"{key}_artifact_name"] = artifact["name"]

            if resolved:
                for key, value in resolved.items():
                    print(f"{key}={value}")
                output = os.environ.get("GITHUB_OUTPUT")
                if output:
                    with open(output, "a", encoding="utf-8") as stream:
                        for key, value in resolved.items():
                            stream.write(f"{key}={value}\n")
            if not pending and all(
                f"{key}_run_id" in resolved and f"{key}_artifact_name" in resolved
                for key in required
            ):
                return resolved
        except (HTTPError, URLError, TimeoutError, KeyError) as error:
            print(f"Coverage artifact lookup failed: {error}. Retrying within the bounded deadline.")
        sleep_fn(15)

    print("Exact-SHA coverage artifact lookup reached its bounded deadline.")
    return {}


if __name__ == "__main__":
    try:
        resolve()
    except Exception as error:  # pragma: no cover - workflow safety net
        print(f"Coverage resolver failed: {error}", file=sys.stderr)
        raise SystemExit(0)
