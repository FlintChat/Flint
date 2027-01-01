import importlib.util
import os
import unittest
from pathlib import Path
from unittest.mock import patch


MODULE_PATH = Path(__file__).parents[2] / ".github" / "scripts" / "resolve_sonar_coverage.py"
SPEC = importlib.util.spec_from_file_location("resolve_sonar_coverage", MODULE_PATH)
MODULE = importlib.util.module_from_spec(SPEC)
assert SPEC and SPEC.loader
SPEC.loader.exec_module(MODULE)


class ResolveSonarCoverageTests(unittest.TestCase):
    def setUp(self):
        self.environment = patch.dict(
            os.environ,
            {
                "GH_TOKEN": "test-token",
                "GITHUB_REPOSITORY": "FlintChat/Flint",
                "ANALYSIS_SHA": "a" * 40,
                "BACKEND_REQUIRED": "true",
                "ANDROID_REQUIRED": "false",
                "SCREENSHARE_REQUIRED": "false",
                "GITHUB_OUTPUT": "",
            },
            clear=False,
        )
        self.environment.start()

    def tearDown(self):
        self.environment.stop()

    def test_missing_filtered_workflows_do_not_wait_after_discovery_grace(self):
        runs = {
            "workflow_runs": [
                {
                    "id": 17,
                    "name": "Backend",
                    "head_sha": "a" * 40,
                    "status": "completed",
                    "conclusion": "success",
                    "run_started_at": "2026-12-31T00:00:00Z",
                }
            ]
        }
        artifacts = {"artifacts": [{"name": "backend-verification-17", "expired": False}]}
        with patch.object(MODULE, "api", side_effect=[runs, artifacts]) as lookup:
            result = MODULE.resolve(
                deadline_seconds=1,
                discovery_grace_seconds=0,
                sleep_fn=lambda _: self.fail("missing filtered workflows must not sleep"),
            )
        self.assertEqual(result["backend_run_id"], "17")
        self.assertEqual(lookup.call_count, 2)

    def test_completed_run_without_coverage_is_unavailable(self):
        runs = {
            "workflow_runs": [
                {
                    "id": 23,
                    "name": "Android",
                    "head_sha": "a" * 40,
                    "status": "completed",
                    "conclusion": "success",
                    "run_started_at": "2026-12-31T00:00:00Z",
                }
            ]
        }
        with patch.dict(os.environ, {"BACKEND_REQUIRED": "false", "ANDROID_REQUIRED": "true"}), \
             patch.object(MODULE, "api", side_effect=[runs, {"artifacts": []}]) as lookup:
            result = MODULE.resolve(
                deadline_seconds=1,
                discovery_grace_seconds=0,
                sleep_fn=lambda _: None,
            )
        self.assertEqual(result, {})
        self.assertEqual(lookup.call_count, 2)

    def test_unfinished_backend_remains_pending_after_discovery_grace(self):
        pending_runs = {
            "workflow_runs": [
                {
                    "id": 31,
                    "name": "Backend",
                    "head_sha": "a" * 40,
                    "status": "in_progress",
                    "conclusion": None,
                    "run_started_at": "2026-12-31T00:00:00Z",
                }
            ]
        }
        completed_runs = {
            "workflow_runs": [
                {
                    "id": 31,
                    "name": "Backend",
                    "head_sha": "a" * 40,
                    "status": "completed",
                    "conclusion": "success",
                    "run_started_at": "2026-12-31T00:00:00Z",
                }
            ]
        }
        artifacts = {"artifacts": [{"name": "backend-verification-31", "expired": False}]}
        with patch.object(
            MODULE, "api", side_effect=[pending_runs, completed_runs, artifacts]
        ):
            result = MODULE.resolve(
                deadline_seconds=30,
                discovery_grace_seconds=0,
                sleep_fn=lambda _: None,
            )
        self.assertEqual(result["backend_run_id"], "31")

    def test_android_only_scope_does_not_require_backend(self):
        with patch.dict(os.environ, {"BACKEND_REQUIRED": "false", "ANDROID_REQUIRED": "true"}):
            runs = {
                "workflow_runs": [{
                    "id": 44,
                    "name": "Android",
                    "head_sha": "a" * 40,
                    "status": "completed",
                    "conclusion": "success",
                    "run_started_at": "2026-12-31T00:00:00Z",
                }]
            }
            artifacts = {"artifacts": [{"name": "sonar-coverage-android-44", "expired": False}]}
            with patch.object(MODULE, "api", side_effect=[runs, artifacts]):
                result = MODULE.resolve(
                    deadline_seconds=1,
                    discovery_grace_seconds=0,
                    sleep_fn=lambda _: self.fail("resolved Android artifact must not sleep"),
                )
        self.assertEqual(result["android_run_id"], "44")


if __name__ == "__main__":
    unittest.main()
