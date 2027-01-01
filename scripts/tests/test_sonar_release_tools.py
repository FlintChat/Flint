"""Exercise release-tool selection using the same shell fragment used by Sonar."""

import os
import shutil
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path


class ReleaseToolSelectionTests(unittest.TestCase):
    def commands(self, event, files):
        workflow = Path(".github/workflows/sonarqube.yml").read_text(encoding="utf-8")
        section = workflow.split("          # Run tool tests on main", 1)[1]
        script = textwrap.dedent(section.split("\n", 1)[1].split("          test -s .sonar/", 1)[0])
        before = """set -euo pipefail
git() {
    [[ "$1 $2 $3" == "diff --quiet base...head" ]] || exit 2
    shift 4
    for target in "$@"; do
        if [[ "$FILES" == "$target" || "$FILES" == "$target/"* ]]; then return 1; fi
    done
    return 0
}
python3() { echo "$*"; }
"""
        with tempfile.TemporaryDirectory() as work:
            env = dict(
                os.environ,
                GITHUB_EVENT_NAME=event,
                BASE_SHA="base",
                ANALYSIS_SHA="head",
                FILES=files,
            )
            result = subprocess.check_output(
                [shutil.which("bash"), "-c", before + script], env=env, cwd=work, text=True
            )
        return result.splitlines()

    def test_unrelated_pr_keeps_the_existing_helper_report_without_extra_suites(self):
        commands = self.commands("pull_request", "screenshare/src/chat.rs")
        self.assertEqual(len(commands), 1)
        self.assertIn("coverage xml", commands[0])
        self.assertIn("scripts/sonar_coverage_helpers.py", commands[0])
        self.assertNotIn("test_windows_installer.py", commands[0])

    def test_only_affected_tools_run_on_pull_requests(self):
        for path, suite, measured in [
            ("deploy/livekit-ddns/watch.py", "test_watch.py", "deploy/livekit-ddns/watch.py"),
            (
                "screenshare/android/scripts/release-policy.json",
                "test_publish_android.py",
                "publish-android.py",
            ),
            ("screenshare/packaging/PKGBUILD", "test_package_arch.py", "package-arch.py"),
            (
                "screenshare/assets/flint-installer.png",
                "test_windows_installer.py",
                "build-windows-installer.py",
            ),
        ]:
            with self.subTest(path=path):
                commands = self.commands("pull_request", path)
                self.assertEqual(len(commands), 2)
                self.assertIn(suite, commands[0])
                self.assertNotIn("test_transfer_update.py", commands[0])
                self.assertIn(measured, commands[-1])

    def test_transfer_code_change_includes_its_own_pr_measurement(self):
        commands = self.commands("pull_request", "screenshare/android/scripts/transfer-update.py")
        self.assertIn("test_transfer_update.py", commands[0])
        self.assertIn("screenshare/android/scripts/transfer-update.py", commands[-1])

    def test_main_and_manual_collect_all_tool_modules_once(self):
        for event in ("push", "workflow_dispatch"):
            with self.subTest(event=event):
                commands = self.commands(event, "")
                self.assertEqual(len(commands), 4)
                for test in (
                    "watch",
                    "publish_android",
                    "transfer_update",
                    "windows_installer",
                    "package_arch",
                ):
                    self.assertEqual("\n".join(commands[:-1]).count("test_" + test + ".py"), 1)
                paths = commands[-1].split("--include=")[1].split(" -o ")[0].split(",")
                self.assertEqual(len(paths), len(set(paths)))
                self.assertTrue(all(Path(path).is_file() for path in paths))
                self.assertIn("screenshare/scripts/installer-sign-callback.py", paths)
                self.assertIn("screenshare/android/scripts/transfer-update.py", paths)

    def test_scanner_keeps_evidence_and_native_lcov_independent(self):
        workflow = Path(".github/workflows/sonarqube.yml").read_text(encoding="utf-8")
        step = (
            workflow.split("id: scanner-args", 1)[1]
            .split("run: |", 1)[1]
            .split("          changed_cpp=", 1)[0]
        )
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work) / ".sonar"
            folder.mkdir()
            for native, evidence in ((False, True), (True, True), (True, False)):
                with self.subTest(native=native, evidence=evidence):
                    for name, needed in (
                        ("rust-coverage.lcov", native),
                        ("evidence.lcov", evidence),
                    ):
                        file = folder / name
                        file.unlink(missing_ok=True)
                        if needed:
                            file.touch()
                    output = subprocess.check_output(
                        [
                            shutil.which("bash"),
                            "-c",
                            "set -eu\n" + textwrap.dedent(step) + '\necho "$extra"',
                        ],
                        cwd=work,
                        text=True,
                    ).split()
                    self.assertEqual(
                        "-Dsonar.javascript.lcov.reportPaths=.sonar/evidence.lcov" in output,
                        evidence,
                    )
                    self.assertEqual(
                        "-Dsonar.rust.lcov.reportPaths=.sonar/rust-coverage.lcov" in output, native
                    )
