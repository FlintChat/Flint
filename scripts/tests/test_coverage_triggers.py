import os
import shutil
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path


class CoverageProducerTriggerTests(unittest.TestCase):
    def test_all_coverage_producers_run_on_main_and_keep_existing_branches(self):
        expected = {
            ".github/workflows/backend.yml": "branches: [main, integration, agent/backend]",
            ".github/workflows/android.yml": "branches: [main, integration]",
            ".github/workflows/screenshare.yml": "branches: [main, integration]",
        }
        for path, branch_line in expected.items():
            text = Path(path).read_text(encoding="utf-8")
            push = text.split("\n  push:\n", 1)[1].split("\n  workflow_dispatch:", 1)[0]
            self.assertIn(branch_line, push)
            self.assertNotIn("\n    paths:", push)

    def test_pull_request_scope_remains_path_aware(self):
        text = Path(".github/workflows/android.yml").read_text(encoding="utf-8")
        pull_request = text.split("\n  pull_request:\n", 1)[1].split("\n  push:\n", 1)[0]
        self.assertIn("paths:", pull_request)
        self.assertIn('      - "sonar-project.properties"', pull_request)

    def test_sonar_main_scope_requires_all_producers_for_pushes(self):
        text = Path(".github/workflows/sonarqube.yml").read_text(encoding="utf-8")
        scope = text.split("- name: Determine coverage producer applicability", 1)[1]
        self.assertIn('if [ "${GITHUB_EVENT_NAME}" != pull_request ]; then', scope)
        self.assertIn("backend=true", scope)
        self.assertIn("android=true", scope)
        self.assertIn("screenshare=true", scope)

    def test_producer_matrix_executes_workflow_scope(self):
        workflow = Path(".github/workflows/sonarqube.yml").read_text(encoding="utf-8")
        step = workflow.split("id: coverage-scope", 1)[1].split("run: |", 1)[1].split("\n      - name:", 1)[0]
        all_reports = {"backend", "android", "screenshare"}
        cases = [
            ("pull_request", ["screenshare/android/kotlin/app/src/main/Chat.kt"], {"android", "screenshare"}),
            ("pull_request", ["screenshare/android/src/lib.rs"], {"screenshare"}),
            ("pull_request", ["screenshare/ui/app.slint"], {"screenshare"}),
            ("pull_request", ["gradle/wrapper/gradle-wrapper.properties"], {"android"}),
            ("pull_request", ["screenshare/update-helper/src/main.rs"], {"screenshare"}),
            ("pull_request", ["contracts/openapi.yaml"], {"backend"}),
            ("pull_request", ["server/src/api.py", "screenshare/src/chat.rs"], {"backend", "screenshare"}),
            ("pull_request", ["screenshare/src/chat.rs"], {"screenshare"}),
            ("pull_request", [".github/workflows/screenshare.yml"], {"screenshare"}),
            ("pull_request", ["screenshare/scripts/task-report.py"], {"screenshare"}),
            ("pull_request", ["server/src/api.py"], {"backend"}),
            ("pull_request", ["screenshare/tests/native_file_drop.cpp"], {"screenshare"}),
            ("pull_request", ["infra/network/inventory.py"], {"backend"}),
            ("pull_request", ["deploy/flint-publisher/native-publish.py"], set()),
            ("pull_request", ["server/src/api.py", "screenshare/android/kotlin/app/build.gradle.kts"], all_reports),
            ("push", [], all_reports),
            ("workflow_dispatch", [], all_reports),
        ]
        for event, files, expected in cases:
            with self.subTest(event=event, files=files), tempfile.TemporaryDirectory() as tmp:
                out = Path(tmp, "outputs")
                env = dict(os.environ, GITHUB_EVENT_NAME=event, BASE_SHA="base", ANALYSIS_SHA="head",
                           GITHUB_OUTPUT=out.as_posix(), FILES="\n".join(files))
                # Stub only the diff input. Execute the actual selection and output logic.
                script = 'git() { test "$*" = "diff --name-only base...head" && echo "$FILES"; }\n'
                subprocess.run([shutil.which("bash"), "-c", script + textwrap.dedent(step)], env=env, check=True)
                values = dict(line.split("=") for line in out.read_text().splitlines())
                self.assertEqual(values, {f"{k}_required": str(k in expected).lower() for k in all_reports})

    def test_main_android_job_produces_jacoco_even_without_kotlin_diff(self):
        workflow = Path(".github/workflows/android.yml").read_text(encoding="utf-8")
        step = workflow.split("id: paths", 1)[1].split("run: |", 1)[1].split("\n  arm64:", 1)[0]
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp, "outputs")
            env = dict(os.environ, GITHUB_REF="refs/heads/main", EVENT_NAME="push", GITHUB_OUTPUT=out.as_posix())
            subprocess.run([shutil.which("bash"), "-c", textwrap.dedent(step)], env=env, check=True)
            self.assertIn("jvm=true", out.read_text().splitlines())

    def test_backend_checks_out_the_same_revision_as_the_scanner(self):
        workflow = Path(".github/workflows/backend.yml").read_text(encoding="utf-8")
        checkout = workflow.split("uses: actions/checkout@", 1)[1].split("      - name:", 1)[0]
        self.assertIn('revision="$(git rev-parse HEAD)"', workflow)
        labels = [line.split("--label ")[1].split()[0] for line in workflow.splitlines()
                  if "org.opencontainers.image.revision=" in line]
        self.assertEqual(labels, ['"org.opencontainers.image.revision=${revision}"'] * 4)
        self.assertIn("ref: ${{ github.event.pull_request.head.sha || github.sha }}", checkout)

    def test_compile_only_job_cannot_claim_the_android_test_runtime_cache(self):
        def primary_and_fallbacks(name):
            workflow = Path(f".github/workflows/{name}.yml").read_text(encoding="utf-8")
            restore = workflow.split("id: gradle-cache", 1)[1].split("      - name:", 1)[0]
            key = next(line.strip()[5:] for line in restore.splitlines() if line.strip().startswith("key: "))
            restore_keys = restore.split("restore-keys: |", 1)[1].splitlines()
            fallbacks = [line.strip() for line in restore_keys if line.strip()]
            self.assertIn("steps.gradle-cache.outputs.cache-primary-key", workflow)
            return key, fallbacks

        runtime, fallbacks = primary_and_fallbacks("android")
        compiler, _ = primary_and_fallbacks("codeql")
        self.assertNotEqual(runtime, compiler)
        self.assertIn("hashFiles(", runtime)
        self.assertTrue(runtime.startswith(fallbacks[0]))
        self.assertFalse(compiler.startswith(fallbacks[0]))
        self.assertTrue(any(compiler.startswith(prefix) for prefix in fallbacks[1:]))

    def test_cache_save_conditions_cover_main_integration_pr_and_manual_dispatch(self):
        for path in (".github/workflows/android.yml", ".github/workflows/screenshare.yml"):
            text = Path(path).read_text(encoding="utf-8")
            self.assertIn("steps.", text)
            self.assertIn("cache-hit != 'true'", text)
            self.assertIn("refs/heads/main", text)
            self.assertIn("refs/heads/integration", text)
            self.assertIn("github.event_name == 'workflow_dispatch'", text)
            self.assertIn("github.event_name == 'push'", text)


if __name__ == "__main__":
    unittest.main()
