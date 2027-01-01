"""Exercise the actual ScreenShare Cobertura producer/consumer contract."""

import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import textwrap
import unittest
import xml.etree.ElementTree as ET

from scripts.sonar_coverage_helpers import normalize_screenshare_tools

WORKFLOWS = Path(".github/workflows")
SCRIPTS = ("package-runtime.py", "headless-checks.py", "task-report.py")
REPORT = "screenshare-python.xml"


def step(workflow, label):
    body = (WORKFLOWS / workflow).read_text(encoding="utf-8").split(label, 1)[1]
    return textwrap.dedent(body.split("run: |", 1)[1].split("\n      - ", 1)[0])


class ScreenShareToolCoverage(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.reports = self.root / ".sonar"
        self.reports.mkdir()
        self.xml = self.reports / REPORT
        self.shell = shutil.which("bash")
        clean = {k: v for k, v in os.environ.items() if not k.startswith("COVERAGE_")}
        self.env = dict(clean, RUNNER_TEMP=self.root.as_posix(), BACKEND_REQUIRED="false",
                        ANDROID_REQUIRED="false", SCREENSHARE_REQUIRED="true")

    def test_collection_keeps_child_hits_and_rejects_missing_or_misaligned_sources(self):
        scripts = self.root / "screenshare/scripts"
        scripts.mkdir(parents=True)
        for script in SCRIPTS:
            (scripts / script).write_text("def f():\n    return 17\n\nf()\n", encoding="utf-8")
        script = step("screenshare.yml", "name: Configure ScreenShare Python coverage")
        # Use the pinned coverage.py already installed by the Sonar workflow.
        script = script[script.index('mkdir -p'):]
        subprocess.run([self.shell, "-c", script], cwd=self.root, env=self.env, check=True)
        entry = self.root / "parent.py"
        entry.write_text("import subprocess, sys\n"
                         "subprocess.run([sys.executable, sys.argv[1]], check=True)\n", encoding="utf-8")
        env = dict(self.env, PYTHONPATH=str(self.root / "screenshare-tools"),
                   COVERAGE_PROCESS_START=str(self.root / "screenshare-tools/coverage.ini"))
        for name in SCRIPTS:
            subprocess.run([sys.executable, str(entry), str(scripts / name)], cwd=self.root, env=env, check=True)
        export = step("screenshare.yml", "name: Export ScreenShare Python coverage")
        subprocess.run([self.shell, "-c", export], cwd=self.root, env=self.env, check=True)
        report = self.root / REPORT
        normalize_screenshare_tools(report, self.root)
        tree = ET.parse(report)
        self.assertEqual(tree.findtext("sources/source"), ".")
        self.assertEqual(len(tree.findall(".//class/lines/line[@number='2'][@hits='1']")), 3)
        for invalid in ("headless-checks.py", "../task-report.py", "screenshare/scripts/not-owned.py"):
            bad = ET.parse(report)
            bad.find(".//class").set("filename", invalid)
            bad.write(self.xml)
            with self.assertRaises(ValueError):
                normalize_screenshare_tools(self.xml, self.root)
        outside = ET.parse(report)
        outside.find("sources/source").text = "../outside"
        outside.write(self.xml)
        with self.assertRaisesRegex(ValueError, "repository root"):
            normalize_screenshare_tools(self.xml, self.root)
        empty = ET.parse(report)
        for line in empty.find(".//class").iter("line"):
            line.set("hits", "0")
        empty.write(self.xml)
        with self.assertRaisesRegex(ValueError, "No executed"):
            normalize_screenshare_tools(self.xml, self.root)
        classes = tree.find(".//classes")
        classes.remove(classes.find("class"))
        tree.write(self.xml)
        with self.assertRaises(ValueError):
            normalize_screenshare_tools(self.xml, self.root)

    def test_one_run_per_linux_suite_with_measurement_and_same_artifact(self):
        linux = (WORKFLOWS / "screenshare.yml").read_text(encoding="utf-8").split("\n  linux:", 1)[1]
        for suite, module in (("packager", "package_runtime"), ("task-workflow", "task_workflow")):
            command = (f"node .github/scripts/test-evidence.mjs run screenshare/artifacts/ci/{suite}.json -- "
                       f"python -m unittest discover -s screenshare/scripts -p test_{module}.py -v")
            self.assertEqual(linux.count(command), 1)
            block = linux.split(command, 1)[0].rsplit("      - name:", 1)[1]
            self.assertIn("COVERAGE_PROCESS_START: ${{ runner.temp }}/screenshare-tools/coverage.ini", block)
            self.assertIn("PYTHONPATH: ${{ runner.temp }}/screenshare-tools", block)
            self.assertLess(linux.index(command), linux.index("name: Export ScreenShare Python coverage"))
        upload = linux.split("name: Export ScreenShare Python coverage", 1)[1].split("retention-days:", 1)[0]
        self.assertIn("sonar-coverage-screenshare-${{ github.run_id }}-${{ github.run_attempt }}", upload)
        self.assertIn("${{ runner.temp }}/screenshare-python.xml", upload)
        self.assertIn("${{ runner.temp }}/rust-coverage.lcov", upload)

    def test_missing_tools_report_blocks_required_native_set_only(self):
        check = step("sonarqube.yml", "name: Require complete exact-SHA coverage set")
        for needed in ("false", "true"):
            run = subprocess.run([self.shell, "-c", check], cwd=self.root, capture_output=True,
                                 env=dict(self.env, SCREENSHARE_REQUIRED=needed), text=True)
            self.assertEqual(run.returncode != 0, needed == "true")
            self.assertEqual(REPORT in run.stderr, needed == "true")

    def test_import_appends_to_other_python_reports_and_keeps_native_flags(self):
        for name in ("backend-coverage.xml", "backend-audit.xml", "migrations.xml",
                     "ci-python-coverage.xml", REPORT, "rust-coverage.lcov"):
            (self.reports / name).touch()
        args = step("sonarqube.yml", "id: scanner-args").split("changed_cpp=", 1)[0]
        result = subprocess.check_output([self.shell, "-c", args + '\necho "$extra"'], cwd=self.root, text=True)
        self.assertIn("-Dsonar.rust.lcov.reportPaths=.sonar/rust-coverage.lcov", result)
        self.assertEqual(result.count("-Dsonar.python.coverage.reportPaths="), 1)
        self.assertIn(".sonar/backend-coverage.xml,.sonar/backend-audit.xml,.sonar/migrations.xml,"
                      ".sonar/ci-python-coverage.xml,.sonar/screenshare-python.xml", result)
