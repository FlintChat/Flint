"""Exercise the audit artifact contract without the network or a second audit run."""

import copy
import os
import shutil
import subprocess
import sys
import tempfile
import textwrap
import unittest
import xml.etree.ElementTree as ET
from pathlib import Path

from scripts.sonar_coverage_helpers import normalize_migrations, validate_backend_audit


class AuditCoverageTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.module = self.root / "server/scripts/backend_audit"
        self.module.mkdir(parents=True)
        self.source = self.module / "worker.py"
        self.source.write_text("def run():\n    return 17\n\nrun()\n", encoding="utf-8")
        self.report = self.root / "audit.xml"

    def measure(self):
        # Keep child coverage data separate from the parent test suite.
        env = dict(os.environ, COVERAGE_FILE=str(self.root / ".child-coverage"))
        for arguments in (
            ["run", "--branch", "--source=server/scripts/backend_audit", str(self.source)],
            ["xml", "-o", str(self.report)],
        ):
            subprocess.run(
                [sys.executable, "-m", "coverage", *arguments],
                env=env,
                cwd=self.root,
                check=True,
                capture_output=True,
            )

    def test_child_only_execution_is_collected_by_the_workflow_configuration(self):
        parent = self.module / "parent.py"
        parent.write_text(
            "import subprocess, sys\nsubprocess.run([sys.executable, sys.argv[1]], check=True)\n",
            encoding="utf-8",
        )
        env = dict(
            os.environ,
            COVERAGE_FILE=str(self.root / "audit.data"),
            COVERAGE_RCFILE=str(Path("server/scripts/backend_audit/coverage.ini").resolve()),
        )
        for args in (
            ["run", "--source=server/scripts/backend_audit", str(parent), str(self.source)],
            ["combine"],
            ["xml", "-o", str(self.report)],
        ):
            subprocess.run(
                [sys.executable, "-m", "coverage", *args],
                env=env,
                cwd=self.root,
                check=True,
                capture_output=True,
            )
        validate_backend_audit(self.report, self.root)
        worker = ET.parse(self.report).find(
            ".//class[@filename='server/scripts/backend_audit/worker.py']"
        )
        hits = {
            int(line.get("number")): int(line.get("hits"))
            for line in worker.findall("./lines/line")
        }
        self.assertGreater(hits[2], 0, "the function body runs only in the child process")

    def test_root_relative_coverage_preserves_hits_and_includes_never_imported_files(self):
        (self.module / "unused.py").write_text("value = 1\n", encoding="utf-8")
        self.measure()
        before = self.report.read_bytes()
        validate_backend_audit(self.report, self.root)
        self.assertEqual(self.report.read_bytes(), before)
        files = {item.attrib["filename"]: item for item in ET.parse(self.report).iter("class")}
        measured = files["server/scripts/backend_audit/worker.py"]
        self.assertTrue(any(int(line.attrib["hits"]) for line in measured.iter("line")))
        unused = files["server/scripts/backend_audit/unused.py"]
        self.assertEqual([line.attrib["hits"] for line in unused.iter("line")], ["0"])

    def test_stale_report_is_rejected_if_a_file_was_added_or_renamed(self):
        self.measure()
        extra = self.module / "added.py"
        extra.write_text("new = True\n", encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "source set"):
            validate_backend_audit(self.report, self.root)
        self.source.unlink()
        with self.assertRaisesRegex(ValueError, "source set"):
            validate_backend_audit(self.report, self.root)

    def test_missing_empty_and_malformed_reports_cannot_pass(self):
        with self.assertRaises(FileNotFoundError):
            validate_backend_audit(self.report, self.root)
        self.report.write_text("<coverage/>", encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "source set"):
            validate_backend_audit(self.report, self.root)
        self.report.write_text("<coverage>", encoding="utf-8")
        with self.assertRaises(ET.ParseError):
            validate_backend_audit(self.report, self.root)

    def test_duplicate_modules_invalid_lines_and_missing_hits_are_rejected(self):
        self.measure()
        original = self.report.read_bytes()
        for case in ("duplicate", "out of bounds", "empty class", "no hits", "repeated line"):
            with self.subTest(case=case):
                tree = ET.ElementTree(ET.fromstring(original))
                classes = tree.find("./packages/package/classes")
                lines = classes.find("./class/lines")
                if case == "duplicate":
                    classes.append(copy.deepcopy(classes[0]))
                elif case == "out of bounds":
                    lines[0].set("number", "500")
                elif case == "empty class":
                    lines.clear()
                elif case == "repeated line":
                    lines.append(copy.deepcopy(lines[0]))
                else:
                    for line in lines:
                        line.set("hits", "0")
                tree.write(self.report)
                with self.assertRaises(ValueError):
                    validate_backend_audit(self.report, self.root)

    def test_audit_tests_are_collected_once_and_application_gate_is_retained(self):
        backend = Path(".github/workflows/backend.yml").read_text(encoding="utf-8")
        self.assertEqual(backend.count("unittest discover -s server/scripts/backend_audit"), 1)
        self.assertNotIn("unittest discover -s scripts/backend_audit", backend)
        self.assertIn("--cov=orbitchat --cov-branch", backend)
        self.assertIn("--cov-fail-under=90", backend)
        self.assertIn("orbitchat-backend-reports/backend-audit.xml", backend)
        workflow = Path(".github/workflows/sonarqube.yml").read_text(encoding="utf-8")
        self.assertIn("backend-verification/backend-audit.xml", workflow)
        self.assertIn(
            "reports+=(.sonar/backend-coverage.xml .sonar/backend-audit.xml .sonar/migrations.xml)",
            workflow,
        )

    def test_migrations_use_the_existing_roundtrip_and_a_separate_report(self):
        backend = Path(".github/workflows/backend.yml").read_text(encoding="utf-8")
        step = backend.split("Verify complete downgrade and re-upgrade", 1)[1].split(
            "      - name:", 1
        )[0]
        self.assertEqual(step.count("alembic downgrade base"), 1)
        self.assertEqual(step.count("alembic upgrade head"), 1)
        self.assertEqual(step.count("alembic check"), 1)
        self.assertIn("coverage run --source=migrations", step)
        self.assertIn("--append -m alembic upgrade head", step)
        self.assertIn("/reports/migrations.xml", step)
        self.assertIn("--cov-fail-under=90", backend)

    def test_migration_mapping_requires_the_checkout_and_preserves_every_hit(self):
        modules = self.root / "server/migrations/versions"
        modules.mkdir(parents=True)
        script = modules / "example.py"
        script.write_text("def upgrade():\n    return 17\n\nupgrade()\n", encoding="utf-8")
        env = dict(os.environ, COVERAGE_FILE=str(self.root / ".migration-data"))
        for arguments in (
            ["run", "--branch", "--source=migrations", str(script)],
            ["xml", "-o", str(self.report)],
        ):
            subprocess.run(
                [sys.executable, "-m", "coverage", *arguments],
                env=env,
                cwd=self.root / "server",
                check=True,
                capture_output=True,
            )
        original = [line.attrib for line in ET.parse(self.report).iter("line")]
        normalize_migrations(self.report, self.root)
        tree = ET.parse(self.report)
        self.assertEqual(
            [entry.get("filename") for entry in tree.iter("class")],
            ["server/migrations/versions/example.py"],
        )
        self.assertEqual([line.attrib for line in tree.iter("line")], original)
        self.assertEqual(tree.findtext("sources/source"), ".")
        with self.assertRaisesRegex(ValueError, "source set"):
            normalize_migrations(self.report, self.root)

    def test_scanner_blocks_each_missing_backend_report(self):
        yml = Path(".github/workflows/sonarqube.yml").read_text(encoding="utf-8")
        step = yml.split("name: Require complete exact-SHA coverage set", 1)[1]
        step = step.split("run: |", 1)[1].split("\n      - name:", 1)[0]
        env = dict(
            os.environ,
            BACKEND_REQUIRED="true",
            SCREENSHARE_REQUIRED="false",
            ANDROID_REQUIRED="false",
        )
        reports = self.root / ".sonar"
        reports.mkdir()
        names = ["backend-coverage.xml", "backend-audit.xml", "migrations.xml"]
        self.measure()
        for missing in names:
            with self.subTest(missing=missing):
                for name in names:
                    if name != missing:
                        shutil.copyfile(self.report, reports / name)
                    else:
                        (reports / name).unlink(missing_ok=True)
                result = subprocess.run(
                    [shutil.which("bash"), "-c", textwrap.dedent(step)],
                    cwd=self.root,
                    env=env,
                    text=True,
                    capture_output=True,
                )
                self.assertNotEqual(0, result.returncode)
                self.assertIn(f".sonar/{missing}", result.stderr)
                self.assertNotIn("Complete exact-SHA coverage set is present", result.stdout)

    def test_scanner_appends_audit_only_when_backend_is_selected(self):
        yml = Path(".github/workflows/sonarqube.yml").read_text(encoding="utf-8")
        step = (
            yml.split("id: scanner-args", 1)[1]
            .split("run: |", 1)[1]
            .split("          changed_cpp=", 1)[0]
        )
        shell = shutil.which("bash")
        reports = self.root / ".sonar"
        reports.mkdir()
        (reports / "ci-python-coverage.xml").touch()
        for backend in [False, True]:
            with self.subTest(backend=backend):
                expected = [".sonar/ci-python-coverage.xml"]
                if backend:
                    (reports / "backend-coverage.xml").touch()
                    (reports / "backend-audit.xml").touch()
                    (reports / "migrations.xml").touch()
                    expected[0:0] = [
                        ".sonar/backend-coverage.xml",
                        ".sonar/backend-audit.xml",
                        ".sonar/migrations.xml",
                    ]
                script = "set -eu\n" + textwrap.dedent(step) + '\necho "$extra"'
                result = subprocess.check_output([shell, "-c", script], cwd=self.root, text=True)
                self.assertEqual(
                    result.strip(), "-Dsonar.python.coverage.reportPaths=" + ",".join(expected)
                )
