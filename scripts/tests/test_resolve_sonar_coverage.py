import importlib.util
import io
import json
import os
import tempfile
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

    def test_exact_sha_selects_latest_live_artifact_and_appends_outputs(self):
        run = {
            "id": 31, "name": "Backend", "head_sha": "a" * 40,
            "status": "completed", "conclusion": "success", "run_started_at": "2027-01-01T10:00:00Z",
        }
        runs = {"workflow_runs": [
            run,
            dict(run, id=32, head_sha="b" * 40, run_started_at="2027-01-01T11:00:00Z"),
            dict(run, id=30, run_started_at="2027-01-01T09:00:00Z"),
        ]}
        artifacts = {"artifacts": [
            {"name": "backend-verification-31-2", "expired": False, "created_at": "2027-01-01T10:10:00Z"},
            {"name": "backend-verification-31-1", "expired": False, "created_at": "2027-01-01T10:05:00Z"},
            {"name": "backend-verification-31-3", "expired": True, "created_at": "2027-01-01T10:15:00Z"},
            {"name": "other", "expired": False, "created_at": "2027-01-01T10:20:00Z"},
        ]}
        for order in ("newest first", "oldest first"):
            with self.subTest(order=order), tempfile.TemporaryDirectory() as tmp:
                if order == "oldest first":
                    runs["workflow_runs"].reverse()
                    artifacts["artifacts"].reverse()
                output = Path(tmp) / "outputs"
                output.write_text("previous=ok\n", encoding="utf-8")
                responses = [io.BytesIO(json.dumps(obj).encode()) for obj in [runs, artifacts]]
                with patch.dict(os.environ, {"GITHUB_OUTPUT": str(output)}), patch.object(
                    MODULE, "urlopen", side_effect=responses
                ) as transport:
                    result = MODULE.resolve(sleep_fn=lambda _: self.fail("unexpected wait"))
                urls = [call.args[0].full_url for call in transport.call_args_list]
                self.assertEqual(urls, [
                    "https://api.github.com/repos/FlintChat/Flint/actions/runs?head_sha=" + "a" * 40 + "&per_page=100",
                    "https://api.github.com/repos/FlintChat/Flint/actions/runs/31/artifacts?per_page=100",
                ])
                self.assertEqual(result, {"backend_run_id": "31", "backend_artifact_name": "backend-verification-31-2"})
                self.assertEqual(dict(line.split("=", 1) for line in output.read_text().splitlines()),
                                 {"previous": "ok", **result})

    def test_newer_failed_run_blocks_reuse_of_an_earlier_success(self):
        run = {"id": 20, "head_sha": "a" * 40, "name": "Backend", "status": "completed",
               "run_started_at": "2027-01-01T10:00:00Z", "conclusion": "success"}
        failed = dict(run, id=21, run_started_at="2027-01-01T10:30:00Z", conclusion="failure")
        with patch.object(MODULE, "api", return_value={"workflow_runs": [failed, run]}) as api:
            self.assertEqual(MODULE.resolve(sleep_fn=lambda _: self.fail("unexpected wait")), {})
            api.assert_called_once()

    def test_missing_token_never_contacts_github(self):
        with patch.dict(os.environ, {"GH_TOKEN": ""}), patch.object(MODULE, "urlopen") as transport:
            self.assertEqual(MODULE.resolve(), {})
            transport.assert_not_called()

    def test_transient_error_and_delayed_discovery_respect_the_deadline(self):
        waits = []
        with patch.object(MODULE.time, "monotonic", side_effect=[0, 0, 15, 15, 30]), patch.object(
            MODULE, "api", side_effect=[TimeoutError(), {"workflow_runs": []}]
        ) as api:
            result = MODULE.resolve(deadline_seconds=30, discovery_grace_seconds=60, sleep_fn=waits.append)
        self.assertEqual(result, {})
        self.assertEqual(waits, [15, 15])
        self.assertEqual(api.call_count, 2)


if __name__ == "__main__":
    unittest.main()
