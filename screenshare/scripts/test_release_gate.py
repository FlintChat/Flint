import importlib.util
import io
import json
import runpy
import subprocess
import sys
from contextlib import redirect_stderr, redirect_stdout
from urllib.error import URLError
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch


ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("release_gate", ROOT / ".github/scripts/release_gate.py")
gate = importlib.util.module_from_spec(spec)
assert spec.loader
spec.loader.exec_module(gate)


class ReleaseGateTests(unittest.TestCase):
    def test_cli_reports_missing_authority_without_creating_outputs(self):
        with tempfile.TemporaryDirectory() as tmp:
            output = Path(tmp) / "job-output"
            argv = [str(gate.__file__), "verify", "--repo", tmp, "--sha", "a" * 40,
                    "--token", "", "--output", str(output)]
            stderr = io.StringIO()
            stdout = io.StringIO()
            with patch.object(sys, "argv", argv), redirect_stderr(stderr), redirect_stdout(stdout):
                with self.assertRaises(SystemExit) as result:
                    runpy.run_path(argv[0], run_name="__main__")
            self.assertEqual(result.exception.code, 1)
            self.assertIn("::error::GITHUB_TOKEN is required", stderr.getvalue())
            self.assertEqual(stdout.getvalue(), "")
            self.assertFalse(output.exists())

    @staticmethod
    def _verify_pull(source_sha: str = "b" * 40, number: int = 442) -> dict:
        return {
            "number": number,
            "head": {"sha": source_sha, "ref": "fix/coverage"},
            "user": {"login": "socir9"},
        }

    @staticmethod
    def _run(name: str, conclusion: str = "success") -> dict:
        return {
            "id": 1,
            "run_attempt": 1,
            "name": name,
            "status": "completed",
            "conclusion": conclusion,
            "head_branch": "fix/coverage",
            "pull_requests": [{"number": 442}],
        }

    def test_verify_fails_fast_on_completed_required_workflow_failure(self):
        release_sha = "a" * 40
        runs = [
            self._run("Backend", "failure"),
            self._run("Integration"),
            self._run("Test evidence structure"),
        ]
        with patch.object(gate, "_git", return_value=release_sha), \
             patch.object(gate, "changed_files", return_value=["server/src/main.py"]), \
             patch.object(gate, "_merged_pr", return_value=self._verify_pull()), \
             patch.object(gate, "_successful_runs", return_value=runs):
            with patch.object(gate.time, "sleep") as sleep, self.assertRaisesRegex(gate.GateError, "Required workflow failed"):
                gate.verify(
                    Path("."), gate.REPOSITORY, release_sha, "refs/heads/main", "token",
                    wait_seconds=30,
                )
            sleep.assert_not_called()

    def test_verify_fails_after_missing_workflow_grace_period(self):
        release_sha = "a" * 40
        with patch.object(gate, "_git", return_value=release_sha), \
             patch.object(gate, "changed_files", return_value=["server/src/main.py"]), \
             patch.object(gate, "_merged_pr", return_value=self._verify_pull()), \
             patch.object(gate, "_successful_runs", return_value=[]), \
             patch.object(gate.time, "monotonic", side_effect=[0, 0, 5]), \
             patch.object(gate.time, "sleep") as sleep:
            with self.assertRaisesRegex(gate.GateError, "did not appear"):
                gate.verify(
                    Path("."), gate.REPOSITORY, release_sha, "refs/heads/main", "token",
                    wait_seconds=5,
                )
            sleep.assert_called_once()

    def test_verify_queued_workflow_can_outlive_missing_grace_and_then_succeed(self):
        release_sha = "a" * 40
        queued = [self._run("Backend", ""), self._run("Integration"), self._run("Test evidence structure")]
        queued[0]["status"] = "in_progress"
        with patch.object(gate, "_git", return_value=release_sha), \
             patch.object(gate, "changed_files", return_value=["server/src/main.py"]), \
             patch.object(gate, "_merged_pr", return_value=self._verify_pull()), \
             patch.object(gate, "_successful_runs", side_effect=[queued, [self._run("Backend"), self._run("Integration"), self._run("Test evidence structure")]]), \
             patch.object(gate.time, "monotonic", side_effect=[0, 0, 200, 200]), \
             patch.object(gate.time, "sleep"):
            result = gate.verify(
                Path("."), gate.REPOSITORY, release_sha, "refs/heads/main", "token",
                wait_seconds=900,
            )
        self.assertTrue(result["ready"])

    def test_scope_keeps_platforms_selective(self):
        scope = gate.classify_paths(["screenshare/android/app/src/Main.kt"])
        self.assertFalse(scope["windows"])
        self.assertFalse(scope["linux"])
        self.assertTrue(scope["android"])
        self.assertEqual(gate.required_workflows(scope), ["ScreenShare", "Android", "CodeQL – Actions, C++, Python, JVM", "Test evidence structure"])

        scope = gate.classify_paths(["server/src/orbitchat/main.py", "compose.test.yaml"])
        self.assertFalse(scope["release"])
        self.assertEqual(
            gate.required_workflows(scope),
            ["Backend", "Integration", "Test evidence structure"],
        )

    def test_shared_native_change_selects_desktop_and_android(self):
        scope = gate.classify_paths(["screenshare/src/rtc.rs"])
        self.assertTrue(scope["windows"])
        self.assertTrue(scope["linux"])
        self.assertTrue(scope["android"])
        self.assertTrue(scope["release"])

    def test_checks_require_exact_success(self):
        runs = [
            {"name": "ScreenShare", "status": "completed", "conclusion": "success"},
            {"name": "Android", "status": "completed", "conclusion": "failure"},
        ]
        states = gate._check_runs(runs, ["ScreenShare", "Android", "Backend"])
        self.assertEqual(states["ScreenShare"], "success")
        self.assertEqual(states["Android"], "completed/failure")
        self.assertEqual(states["Backend"], "missing")

    def test_new_failure_blocks_old_success(self):
        runs = [
            dict(id=12, name="Android", status="completed", conclusion="failure"),
            dict(id=11, name="Android", status="completed", conclusion="success"),
        ]
        self.assertEqual(gate._check_runs(runs, ["Android"]), {"Android": "completed/failure"})

    def test_scope_uses_first_parent_diff(self):
        with tempfile.TemporaryDirectory() as directory:
            repo = Path(directory)
            def run(*args):
                import subprocess
                return subprocess.run(["git", *args], cwd=repo, check=True, capture_output=True, text=True)
            run("init", "-q")
            run("config", "user.email", "test@example.invalid")
            run("config", "user.name", "Test")
            (repo / "README.md").write_text("base\n")
            run("add", ".")
            run("commit", "-qm", "base")
            (repo / "screenshare").mkdir()
            (repo / "screenshare/client.rs").write_text("changed\n")
            run("add", ".")
            run("commit", "-qm", "client")
            sha = run("rev-parse", "HEAD").stdout.strip()
            self.assertEqual(gate.changed_files(repo, sha), ["screenshare/client.rs"])

    def test_release_jobs_bind_downstream_checkouts_to_event_sha(self):
        workflow = (ROOT / ".github/workflows/release-after-green.yml").read_text()
        downstream = workflow.split("  build-windows:", 1)[1]
        self.assertNotIn("ref: main", downstream)
        self.assertNotIn("ref: ${{ needs.gate.outputs.release_sha }}", downstream)
        gate = workflow.split("  gate:", 1)[1].split("  build-windows:", 1)[0]
        self.assertIn("ref: main", gate)
        jobs = (
            "build-windows",
            "build-linux",
            "sign-manifest",
            "build-android",
            "publish",
        )
        starts = sorted((workflow.index(f"\n  {job}:") + 1, job) for job in jobs)
        for index, (_, job) in enumerate(starts):
            end = starts[index + 1][0] if index + 1 < len(starts) else len(workflow)
            block = workflow[starts[index][0] : end]
            self.assertIn("ref: ${{ github.sha }}", block, job)
            self.assertIn("needs.gate.outputs.release_sha == github.sha", block, job)
        self.assertEqual(downstream.count("ref: ${{ github.sha }}"), 5)
        self.assertEqual(downstream.count("--release-sha ${{ github.sha }}"), 1)

    def test_server_auto_update_uses_trusted_updater_and_target_sha(self):
        workflow = (ROOT / ".github/workflows/server-auto-update.yml").read_text()
        self.assertIn("ref: ${{ github.sha }}", workflow)
        self.assertIn("path: trusted", workflow)
        self.assertIn("trusted/deploy/flint-server-update.sh", workflow)
        self.assertIn("FLINT_TARGET_SHA: ${{ inputs.sha || github.sha }}", workflow)
        self.assertIn("--sha \"$sha\"", workflow)


    def test_windows_certificate_transition_gate(self):
        transition_path = ROOT / ".github/scripts/windows_certificate_transition.py"
        transition_spec = importlib.util.spec_from_file_location("windows_certificate_transition", transition_path)
        transition = importlib.util.module_from_spec(transition_spec)
        assert transition_spec.loader
        transition_spec.loader.exec_module(transition)
        thumb = "62BEABA6D7F0D164589744CB981F846EA7C151F1"
        self.assertFalse(transition.windows_transition_allows_publish(True, None, thumb))
        self.assertFalse(transition.windows_transition_allows_publish(True, "true", thumb))
        self.assertFalse(transition.windows_transition_allows_publish(True, "3D7149FD66EA7AE23FA2EFFFC65DD20708064832", thumb))
        self.assertTrue(transition.windows_transition_allows_publish(True, thumb, thumb))
        self.assertTrue(transition.windows_transition_allows_publish(False, None, thumb))

    def test_windows_transition_gate_precedes_publish_steps(self):
        workflow = (ROOT / ".github/workflows/release-after-green.yml").read_text(encoding="utf-8")
        gate = workflow.index("windows_certificate_transition.py")
        android_publish = workflow.index("Publish Android over restricted SSH")
        windows_publish = workflow.index("Publish with the pre-installed least-privilege command")
        self.assertLess(gate, android_publish)
        self.assertLess(gate, windows_publish)


    def test_signing_thumbprint_matches_trust_and_workflows(self):
        trust = json.loads((ROOT / "screenshare/update-core/update-trust.json").read_text(encoding="utf-8"))
        thumb = trust["windowsPublisher"]["thumbprints"][-1]
        self.assertEqual(thumb, "62BEABA6D7F0D164589744CB981F846EA7C151F1")
        workflow = (ROOT / ".github/workflows/release-after-green.yml").read_text(encoding="utf-8")
        smoke = (ROOT / ".github/workflows/server-windows-signing-smoke.yml").read_text(encoding="utf-8")
        config = (ROOT / ".github/scripts/configure-release-runner.py").read_text(encoding="utf-8")
        self.assertIn("SIGNING_CERTIFICATE_THUMBPRINT: " + thumb, workflow)
        self.assertIn("SIGNING_CERTIFICATE_THUMBPRINT:  " + thumb, smoke)
        self.assertIn(thumb, config)
        self.assertNotIn("SIGNING_CERTIFICATE_THUMBPRINT: 3D7149FD66EA7AE23FA2EFFFC65DD20708064832", smoke)



class ReleaseCommandTests(unittest.TestCase):
    """Run the real gate against local git history and in-memory HTTP responses."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.repo = Path(tmp.name)
        self.git("init", "-q")
        self.git("config", "user.email", "test@example.invalid")
        self.git("config", "user.name", "Test")
        self.git("config", "commit.gpgsign", "false")
        source = self.repo / "server" / "api.py"
        source.parent.mkdir()
        source.write_text("pass", encoding="utf-8")
        self.git("add", "server/api.py")
        self.git("commit", "-qm", "base")
        self.sha = self.git("rev-parse", "HEAD")
        self.git("update-ref", "refs/remotes/origin/main", self.sha)
        self.output = self.repo / "outputs"
        self.pull = {
            **ReleaseGateTests._verify_pull(),
            "merged_at": "2026-12-30T12:00:00Z",
            "merge_commit_sha": self.sha,
            "base": {"ref": "main"},
        }
        self.pull["head"]["repo"] = {"full_name": gate.REPOSITORY}
        self.runs = [
            {
                **ReleaseGateTests._run(name),
                "event": "pull_request",
                "head_sha": "b" * 40,
                "repository": {"full_name": gate.REPOSITORY},
                "head_repository": {"full_name": gate.REPOSITORY},
                "path": f".github/workflows/{file}.yml",
            }
            for name, file in [
                ("Backend", "backend"), ("Integration", "integration"),
                ("Test evidence structure", "test-evidence"),
            ]
        ]
        self.responses = {
            f"/commits/{self.sha}/pulls": [{"number": None}, {"number": 442}],
            "/pulls/442": self.pull,
            "/actions/runs?head_sha=" + "b" * 40 + "&per_page=100": {
                "total_count": len(self.runs), "workflow_runs": self.runs,
            },
        }
        self.argv = [
            "verify", "--repo", str(self.repo), "--repository", gate.REPOSITORY,
            "--ref", "refs/heads/main", "--sha", self.sha, "--token", "offline",
            "--output", str(self.output),
        ]
        transport = patch.object(gate, "urlopen", side_effect=self.respond)
        self.http = transport.start()
        self.addCleanup(transport.stop)

    def git(self, *args):
        return subprocess.check_output(["git", *args], cwd=self.repo, text=True).strip()

    def respond(self, request, timeout):
        base = "https://api.github.com/repos/FlintChat/Flint"
        self.assertTrue(request.full_url.startswith(base))
        self.assertEqual(request.get_header("Authorization"), "Bearer offline")
        self.assertGreater(timeout, 0)
        data = self.responses[request.full_url.removeprefix(base)]
        return io.BytesIO(json.dumps(data).encode())

    def test_initial_scope_and_verified_outputs_match_the_actual_checkout(self):
        with redirect_stdout(io.StringIO()) as stdout:
            self.assertEqual(gate.main(["scope", "--repo", str(self.repo), "--sha", self.sha]), 0)
        scope = json.loads(stdout.getvalue())
        self.assertEqual(scope["paths"], ["server/api.py"])
        self.assertTrue(scope["backend"])
        self.assertFalse(scope["release"])
        self.http.assert_not_called()
        self.output.write_text("preserved=1\n", encoding="utf-8")
        with redirect_stdout(io.StringIO()) as stdout:
            self.assertEqual(gate.main(self.argv), 0)
        result = json.loads(stdout.getvalue())
        outputs = dict(line.split("=", 1) for line in self.output.read_text().splitlines())
        self.assertEqual(outputs["preserved"], "1")
        self.assertEqual(outputs["source_sha"], "b" * 40)
        self.assertEqual(outputs["release_sha"], self.sha)
        self.assertEqual(outputs["backend"], "true")
        self.assertEqual(outputs["release"], "false")
        self.assertEqual(json.loads(outputs["paths"]), ["server/api.py"])
        self.assertEqual(json.loads(outputs["checks"]), {
            "Backend": "success", "Integration": "success", "Test evidence structure": "success",
        })
        self.assertEqual(result["checks"], json.loads(outputs["checks"]))
        self.assertEqual(result["pr"], 442)
        self.assertNotIn("offline", self.output.read_text())

    def test_invalid_cli_identity_and_outdated_checkout_never_reach_the_api(self):
        for option, value, reason in [
            ("--token", "", "GITHUB_TOKEN"), ("--repository", "owner/fork", "only for"),
            ("--ref", "refs/heads/other", "only from"), ("--sha", "a" * 39, "lowercase"),
            ("--sha", "G" * 40, "lowercase"), ("--sha", "a" * 40, "origin/main"),
        ]:
            with self.subTest(option=option, value=value):
                with self.assertRaisesRegex(gate.GateError, reason):
                    gate.main([*self.argv, option, value])
        self.git("commit", "--allow-empty", "-qm", "advanced")
        with self.assertRaisesRegex(gate.GateError, "origin/main"):
            gate.main([*self.argv, "--sha", self.git("rev-parse", "HEAD")])
        self.http.assert_not_called()
        self.assertFalse(self.output.exists())

    def test_merged_pr_must_be_unique_trusted_and_bound_to_this_main_commit(self):
        for field, value in [
            ("merged_at", None), ("base", {"ref": "other"}), ("merge_commit_sha", "d" * 40),
            ("user", {"login": "outside"}), ("head", {"repo": {"full_name": "other/fork"}}),
        ]:
            with self.subTest(field=field), patch.dict(self.pull, {field: value}):
                with self.assertRaisesRegex(gate.GateError, "found 0"):
                    gate.main(self.argv)
        self.responses[f"/commits/{self.sha}/pulls"].append({"number": 443})
        self.responses["/pulls/443"] = {**self.pull, "number": 443}
        with self.assertRaisesRegex(gate.GateError, "found 2"):
            gate.main(self.argv)
        self.assertFalse(self.output.exists())

    def test_malformed_pr_head_prevents_workflow_lookup(self):
        self.pull["head"]["sha"] = "invalid"
        with self.assertRaisesRegex(gate.GateError, "head SHA is invalid"):
            gate.main(self.argv)
        self.assertEqual(self.http.call_count, 2)
        self.assertFalse(self.output.exists())

    def test_foreign_or_unrelated_success_cannot_satisfy_backend(self):
        for field, value in [
            ("event", "push"), ("head_sha", self.sha), ("path", ".github/workflows/other.yml"),
            ("repository", {"full_name": "outside/repo"}),
            ("head_repository", {"full_name": "outside/repo"}),
            ("head_branch", "other"), ("pull_requests", [{"number": 443}]),
        ]:
            with self.subTest(field=field), patch.dict(self.runs[0], {field: value}):
                with self.assertRaisesRegex(gate.GateError, '"Backend": "missing"'):
                    gate.main(self.argv)
        self.assertFalse(self.output.exists())

    def test_incomplete_run_list_or_transport_failure_cannot_create_outputs(self):
        for data in self.responses.values():
            if "total_count" in data:
                data["total_count"] += 1
        with self.assertRaisesRegex(gate.GateError, "Incomplete Actions"):
            gate.main(self.argv)
        self.http.side_effect = URLError("unavailable")
        with self.assertRaisesRegex(gate.GateError, "GitHub API request failed"):
            gate.main(self.argv)
        self.assertFalse(self.output.exists())

    def test_in_progress_check_with_no_wait_budget_blocks_without_sleep(self):
        self.runs[0].update(status="in_progress", conclusion=None)
        with patch.object(gate.time, "sleep") as pause:
            with self.assertRaisesRegex(gate.GateError, "not green"):
                gate.main(self.argv)
            pause.assert_not_called()
        self.assertFalse(self.output.exists())


if __name__ == "__main__":
    unittest.main()
