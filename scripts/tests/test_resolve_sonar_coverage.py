import importlib.util
import io
import json
import os
import subprocess
import sys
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

    def test_screenshare_disappears_after_grace_then_completes_on_same_sha(self):
        run = {"id": 31, "name": "ScreenShare", "head_sha": "a" * 40,
               "status": "in_progress", "run_started_at": "2027-01-01T10:00:00Z"}
        responses = [
            {"workflow_runs": [run]},
            {"workflow_runs": []},
            {"workflow_runs": [dict(run, status="completed", conclusion="success")]},
            {"artifacts": [{"name": "sonar-coverage-screenshare-31-1", "expired": False}]},
        ]
        with patch.dict(os.environ, {"BACKEND_REQUIRED": "false", "SCREENSHARE_REQUIRED": "true"}), \
             patch.object(MODULE, "api", side_effect=responses):
            result = MODULE.resolve(discovery_grace_seconds=0, sleep_fn=lambda _: None)
        self.assertEqual(result, {"screenshare_run_id": "31",
                                  "screenshare_artifact_name": "sonar-coverage-screenshare-31-1"})

    def test_partial_or_older_snapshots_never_publish_outputs(self):
        backend = {"id": 41, "name": "Backend", "head_sha": "a" * 40, "run_attempt": 2,
                   "status": "in_progress", "run_started_at": "2027-01-01T10:00:00Z"}
        done = dict(backend, status="completed", conclusion="success")
        android = dict(done, id=35, name="Android", run_attempt=1)
        snapshots = iter([
            [backend, android],
            [dict(done, id=40), android],  # same second, different run
            [dict(done, run_attempt=1), android],
            [dict(done, conclusion="failure"), android],
        ])

        def request(url, token):
            if "/artifacts?" not in url:
                return {"workflow_runs": next(snapshots)}
            if "/35/" in url:
                return {"artifacts": [{"name": "sonar-coverage-android-35-1", "expired": False}]}
            return {"artifacts": [{"name": "backend-verification-40-1", "expired": False}]}

        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "outputs"
            path.write_text("before=kept\n")
            waits = []
            with patch.dict(os.environ, {"GITHUB_OUTPUT": str(path), "ANDROID_REQUIRED": "true"}), \
                 patch.object(MODULE, "api", side_effect=request):
                result = MODULE.resolve(discovery_grace_seconds=0, sleep_fn=waits.append)
            self.assertEqual(result, {})
            self.assertEqual(waits, [15, 15, 15])
            self.assertEqual(path.read_text(), "before=kept\n")

    def test_delayed_artifact_can_come_from_first_attempt_of_successful_rerun(self):
        run = {"id": 31, "name": "Backend", "head_sha": "a" * 40, "run_attempt": 2,
               "status": "completed", "conclusion": "success"}
        runs = {"workflow_runs": [run]}
        artifact = {"name": "backend-verification-31-1", "expired": False,
                    "workflow_run": {"id": 31, "head_sha": "a" * 40}}
        responses = [
            runs, {"artifacts": []},
            runs, {"artifacts": [dict(artifact, expired=True),
                                 dict(artifact, name="backend-verification-3-1"),
                                 dict(artifact, name="backend-verification-31-2\ninjected=true"),
                                 dict(artifact, workflow_run={"id": 31, "head_sha": "b" * 40})]},
            runs, {"artifacts": [artifact]},
        ]
        waits = []
        with patch.object(MODULE, "api", side_effect=responses):
            result = MODULE.resolve(sleep_fn=waits.append)
        self.assertEqual(waits, [15, 15])
        self.assertEqual(result, {"backend_run_id": "31", "backend_artifact_name": "backend-verification-31-1"})

    def test_only_final_complete_set_is_written_after_pending_producer_and_rerun(self):
        backend = {"id": 31, "name": "Backend", "head_sha": "a" * 40, "run_attempt": 1,
                   "status": "completed", "conclusion": "success"}
        android = dict(backend, id=44, name="Android", conclusion="failure")
        screenshare = dict(backend, id=55, name="ScreenShare", status="in_progress", conclusion=None)
        runs = [
            {"workflow_runs": [backend, android, screenshare]},
            {"workflow_runs": [backend, dict(android, run_attempt=2, conclusion="success"),
                               dict(screenshare, status="completed", conclusion="success")]},
        ]
        names = {31: "backend-verification-31-1", 44: "sonar-coverage-android-44-2",
                 55: "sonar-coverage-screenshare-55-1"}
        responses = runs + [{"artifacts": [{"name": name, "expired": False}]} for name in names.values()]
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "outputs"
            path.write_text("before=kept\n")
            with patch.dict(os.environ, {"GITHUB_OUTPUT": str(path), "ANDROID_REQUIRED": "true",
                                        "SCREENSHARE_REQUIRED": "true"}), \
                 patch.object(MODULE, "api", side_effect=responses):
                result = MODULE.resolve(sleep_fn=lambda _: self.assertEqual(path.read_text(), "before=kept\n"))
            self.assertEqual(result["android_artifact_name"], names[44])
            self.assertEqual(result["backend_artifact_name"], names[31])
            self.assertEqual(result["screenshare_artifact_name"], names[55])
            self.assertEqual(len(path.read_text().splitlines()), 7)

    def test_expired_lookup_logs_only_error_type_and_does_not_publish(self):
        run = {"id": 31, "name": "Backend", "head_sha": "a" * 40,
               "status": "completed", "conclusion": "success"}
        failures = [ConnectionResetError("untrusted response"), {"workflow_runs": [run]}, {"artifacts": []}]
        now = [0]
        waits = []

        def advance(seconds):
            waits.append(seconds)
            now[0] += seconds

        with patch.object(MODULE.time, "monotonic", side_effect=lambda: now[0]), \
             patch.object(MODULE, "api", side_effect=failures), patch("sys.stdout", new_callable=io.StringIO) as log:
            result = MODULE.resolve(deadline_seconds=24, sleep_fn=advance)
        self.assertEqual(result, {})
        self.assertEqual(waits, [15, 9])
        self.assertNotIn("untrusted response", log.getvalue())
        self.assertIn("ConnectionResetError", log.getvalue())

    def test_artifact_returned_after_deadline_is_not_written(self):
        run = {"id": 31, "name": "Backend", "head_sha": "a" * 40,
               "status": "completed", "conclusion": "success"}
        now = [0]

        def request(url, token):
            if "/artifacts?" in url:
                now[0] = 12
                return {"artifacts": [{"name": "backend-verification-31", "expired": False}]}
            return {"workflow_runs": [run]}

        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "outputs"
            with patch.dict(os.environ, {"GITHUB_OUTPUT": str(path)}), \
                 patch.object(MODULE.time, "monotonic", side_effect=lambda: now[0]), \
                 patch.object(MODULE, "api", side_effect=request):
                result = MODULE.resolve(deadline_seconds=10, sleep_fn=lambda _: self.fail("unexpected wait"))
            self.assertEqual(result, {})
            self.assertFalse(path.exists())

    def test_unseen_required_producer_is_unavailable_after_grace(self):
        with patch.object(MODULE, "api", return_value={"workflow_runs": []}):
            result = MODULE.resolve(
                discovery_grace_seconds=0, sleep_fn=lambda _: self.fail("unexpected wait")
            )
        self.assertEqual(result, {})

    def test_no_producers_requires_no_requests_or_output(self):
        with patch.dict(os.environ, {"BACKEND_REQUIRED": "false"}), patch.object(MODULE, "api") as lookup:
            self.assertEqual(MODULE.resolve(), {})
            lookup.assert_not_called()

    def test_partial_snapshot_at_deadline_never_leaves_previous_artifacts_in_output(self):
        backend = {"id": 31, "name": "Backend", "head_sha": "a" * 40,
                   "status": "completed", "conclusion": "success"}
        android = dict(backend, id=44, name="Android")
        now = [0]

        def request(url, token):
            if "/31/artifacts" in url:
                return {"artifacts": [{"name": "backend-verification-31", "expired": False}]}
            if "/44/artifacts" in url:
                return {"artifacts": []}
            return {"workflow_runs": [backend, android] if now[0] == 0 else [backend]}

        def advance(seconds):
            now[0] += seconds

        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "outputs"
            with patch.dict(os.environ, {"GITHUB_OUTPUT": str(path), "ANDROID_REQUIRED": "true"}), \
                 patch.object(MODULE.time, "monotonic", side_effect=lambda: now[0]), \
                 patch.object(MODULE, "api", side_effect=request):
                result = MODULE.resolve(deadline_seconds=30, discovery_grace_seconds=5, sleep_fn=advance)
            self.assertEqual(now[0], 30)
            self.assertEqual(result, {})
            self.assertFalse(path.exists())

    def test_cli_fails_with_required_producers_and_no_token_but_allows_empty_scope(self):
        for required in ("true", "false"):
            with self.subTest(required=required):
                env = dict(os.environ, GH_TOKEN="", BACKEND_REQUIRED=required, SCREENSHARE_REQUIRED=required)
                process = subprocess.run(
                    [sys.executable, str(MODULE_PATH)], env=env, capture_output=True, text=True, timeout=10,
                )
                if required == "true":
                    self.assertEqual(process.returncode, 1)
                    self.assertIn("Backend, ScreenShare", process.stderr)
                    self.assertNotIn("Android", process.stderr)
                else:
                    self.assertEqual(process.returncode, 0)
                    self.assertEqual(process.stdout, "")
                    self.assertEqual(process.stderr, "")

    def test_future_attempt_invalidates_entire_artifact_snapshot_until_confirmed(self):
        run = {"id": 31, "name": "Backend", "head_sha": "a" * 40, "run_attempt": 1,
               "status": "completed", "conclusion": "success"}
        older = {"name": "backend-verification-31-1", "expired": False}
        newer = {"name": "backend-verification-31-2", "expired": False}
        for order in ([newer, older], [older, newer]):
            with self.subTest(first=order[0]["name"]):
                responses = [
                    {"workflow_runs": [run]}, {"artifacts": order},
                    {"workflow_runs": [dict(run, run_attempt=2, conclusion="failure")]},
                ]
                with patch.object(MODULE, "api", side_effect=responses):
                    self.assertEqual(MODULE.resolve(sleep_fn=lambda _: None), {})

    def test_zero_attempt_is_not_a_valid_artifact(self):
        run = {"id": 31, "name": "Backend", "head_sha": "a" * 40, "run_attempt": 1,
               "status": "completed", "conclusion": "success"}
        responses = [{"workflow_runs": [run]},
                     {"artifacts": [{"name": "backend-verification-31-0", "expired": False}]}]
        with patch.object(MODULE, "api", side_effect=responses):
            self.assertEqual(MODULE.resolve(discovery_grace_seconds=0), {})

    def test_cli_reports_missing_outputs_and_suppresses_transport_details(self):
        for reason in ("failed", "exception", "success"):
            run = {"id": 31, "name": "Backend", "head_sha": "a" * 40,
                   "status": "completed", "conclusion": "success" if reason == "success" else "failure"}
            responses = [RuntimeError("untrusted response")] if reason == "exception" else [
                {"workflow_runs": [run]}, {"artifacts": [{"name": "backend-verification-31", "expired": False}]}
            ]
            with self.subTest(reason=reason), patch.object(MODULE, "api", side_effect=responses), \
                 patch("sys.stderr", new_callable=io.StringIO) as errors:
                self.assertEqual(MODULE.main(), 0 if reason == "success" else 1)
                self.assertNotIn("untrusted response", errors.getvalue())
                if reason == "failed":
                    self.assertIn("Backend", errors.getvalue())

    def test_initial_outage_does_not_spend_discovery_grace(self):
        run = {"id": 31, "name": "Backend", "head_sha": "a" * 40,
               "status": "completed", "conclusion": "success"}
        responses = [TimeoutError(), {"workflow_runs": []}, {"workflow_runs": [run]},
                     {"artifacts": [{"name": "backend-verification-31", "expired": False}]}]
        now = [0]

        def advance(seconds):
            now[0] += seconds

        with patch.object(MODULE.time, "monotonic", side_effect=lambda: now[0]), \
             patch.object(MODULE, "api", side_effect=responses):
            result = MODULE.resolve(deadline_seconds=45, discovery_grace_seconds=15, sleep_fn=advance)
        self.assertEqual(result["backend_run_id"], "31")
        self.assertEqual(now[0], 30)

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

    def test_rerunning_an_older_success_does_not_supersede_a_newer_pending_run(self):
        older = {
            "id": 30, "name": "Backend", "head_sha": "a" * 40, "run_attempt": 2,
            "created_at": "2027-01-01T09:00:00Z", "run_started_at": "2027-01-01T11:00:00Z",
            "status": "completed", "conclusion": "success",
        }
        newer = dict(older, id=31, run_attempt=1, status="in_progress", conclusion=None,
                     created_at="2027-01-01T10:00:00Z", run_started_at="2027-01-01T10:00:00Z")
        self.assertEqual(MODULE.latest_run([older, newer], "Backend")["id"], 31)
        responses = [
            {"workflow_runs": [older, newer]},
            {"workflow_runs": [dict(newer, status="completed", conclusion="success"), older]},
            {"artifacts": [{"name": "backend-verification-31-1", "expired": False}]},
        ]
        with patch.object(MODULE, "api", side_effect=responses) as lookup, patch.object(
            MODULE, "write_outputs"
        ) as publish:
            def check_pending(_delay):
                publish.assert_not_called()
                self.assertEqual(lookup.call_count, 1)

            result = MODULE.resolve(sleep_fn=check_pending)
            publish.assert_called_once_with({
                "backend_run_id": "31", "backend_artifact_name": "backend-verification-31-1",
            })
            self.assertEqual(result["backend_run_id"], "31")
            self.assertEqual(lookup.call_count, 3)
            self.assertIn("/runs/31/artifacts?", lookup.call_args.args[0])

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
