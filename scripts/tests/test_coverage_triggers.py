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

    def test_robolectric_sdk_cache_is_scoped_and_never_saved_from_pull_requests(self):
        workflow = Path(".github/workflows/android.yml").read_text(encoding="utf-8")
        path = "~/.m2/repository/org/robolectric/android-all-instrumented"
        self.assertEqual(workflow.count("path: " + path), 2)
        restore = workflow.split("id: robolectric-cache", 1)[1].split("      - name:", 1)[0]
        self.assertIn("uses: actions/cache/restore@", restore)
        self.assertIn("path: " + path, restore)
        self.assertIn("hashFiles(", restore)
        self.assertLess(workflow.index("id: robolectric-cache"), workflow.index(":compose:app:testDebugUnitTest"))
        save = workflow.split("name: Save Robolectric SDK", 1)[1].split("      - name:", 1)[0]
        self.assertIn("uses: actions/cache/save@", save)
        self.assertIn("path: " + path, save)
        self.assertIn("steps.robolectric-cache.outputs.cache-primary-key", save)
        self.assertIn("github.ref == 'refs/heads/main'", save)
        self.assertIn("github.event_name == 'push'", save)
        self.assertNotIn("pull_request", save)
        self.assertLess(workflow.index("name: Upload SonarQube JVM coverage artifact"),
                        workflow.index("name: Save Robolectric SDK"))

    def test_only_main_producers_can_seed_a_missing_robolectric_sdk(self):
        import ast
        import itertools

        workflow = Path(".github/workflows/android.yml").read_text(encoding="utf-8")
        save = workflow.split("name: Save Robolectric SDK", 1)[1]
        condition = " ".join(save.split("if: >-", 1)[1].split("uses:", 1)[0].split())
        condition = condition.replace("&&", " and ").replace("||", " or ")

        def evaluate(node):
            # Accept just the workflow's boolean operators and literal comparisons.
            if isinstance(node, ast.BoolOp):
                combine = all if isinstance(node.op, ast.And) else any
                return combine(evaluate(term) for term in node.values)
            if isinstance(node, ast.Compare) and len(node.ops) == 1:
                left = ast.literal_eval(node.left)
                right = ast.literal_eval(node.comparators[0])
                if isinstance(node.ops[0], ast.Eq):
                    return left == right
                if isinstance(node.ops[0], ast.NotEq):
                    return left != right
            self.fail(f"Unsupported cache condition: {ast.dump(node)}")

        events = ("push", "workflow_dispatch", "pull_request", "pull_request_target")
        refs = ("refs/heads/main", "refs/heads/integration", "refs/pull/42/merge")
        for event, ref, hit in itertools.product(events, refs, ("true", "false", "")):
            with self.subTest(event=event, ref=ref, hit=hit):
                expression = condition.replace("github.ref", repr(ref)).replace("github.event_name", repr(event))
                expression = expression.replace("steps.robolectric-cache.outputs.cache-hit", repr(hit))
                allowed = event in ("push", "workflow_dispatch") and ref == "refs/heads/main" and hit != "true"
                self.assertEqual(evaluate(ast.parse(expression, mode="eval").body), allowed)

    def test_robolectric_rejects_broken_or_unverified_cached_jars(self):
        import hashlib

        workflow = Path(".github/workflows/android.yml").read_text(encoding="utf-8")
        check = workflow.split("name: Check Robolectric SDK integrity", 1)[1]
        script = textwrap.dedent(check.split("run: |", 1)[1].split("\n      - name:", 1)[0])
        with tempfile.TemporaryDirectory() as root:
            home = Path(root)
            jar = home / ".m2/repository/org/robolectric/android-all-instrumented/fixture/android.jar"
            jar.parent.mkdir(parents=True)
            def check_cache():
                return subprocess.run([shutil.which("bash"), "-c", script],
                                      env=dict(os.environ, HOME=home.as_posix()),
                                      capture_output=True, timeout=10).returncode

            self.assertNotEqual(check_cache(), 0, "an empty SDK cache is not usable")
            data = b"fixture"
            digest = hashlib.sha512(data).hexdigest()
            for payload, checksum, expected in ((data, digest, True), (b"partial", digest, False),
                                                (data, None, False)):
                with self.subTest(payload=payload, checksum_present=checksum is not None):
                    jar.write_bytes(payload)
                    sidecar = jar.with_suffix(".jar.sha512")
                    if checksum is not None:
                        sidecar.write_text(checksum)
                    else:
                        sidecar.unlink(missing_ok=True)
                    self.assertEqual(check_cache() == 0, expected)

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
