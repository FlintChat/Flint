import json
import tempfile
import unittest
from pathlib import Path
import xml.etree.ElementTree as ET

from scripts.sonar_coverage_helpers import filter_compile_commands, prune_jacoco_report, prune_jacoco_reports


class SonarCoverageHelperTests(unittest.TestCase):
    def test_compile_database_keeps_driver_and_drops_internal_cc1(self):
        driver = {"arguments": ["clang++-21", "-c", "native_file_drop.cpp"]}
        internal = {"arguments": ["clang", "-cc1", "-triple", "x86_64"]}
        self.assertEqual(filter_compile_commands([driver, internal]), [driver])

    def test_compile_database_rejects_internal_only_database(self):
        with self.assertRaises(ValueError):
            filter_compile_commands([{"arguments": ["clang", "-cc1"]}])

    def test_empty_jacoco_report_set_is_a_noop(self):
        self.assertEqual(prune_jacoco_reports([], [Path("screenshare/android/kotlin/app/src/main")]), set())

    def test_jacoco_pruner_preserves_local_nested_classes_and_counters(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source_root = root / "src"
            source = source_root / "dev/flint/Local.kt"
            source.parent.mkdir(parents=True)
            source.write_text("class Local\n", encoding="utf-8")
            report = root / "jacoco.xml"
            report.write_text(
                """<report name="test"><package name="dev/flint">
                <class name="dev/flint/Local" sourcefilename="Local.kt"><counter type="LINE" missed="0" covered="2"/></class>
                <class name="dev/flint/Local$Nested" sourcefilename="Local.kt"><counter type="LINE" missed="1" covered="1"/></class>
                <class name="dev/flint/Effects" sourcefilename="Effects.kt"><counter type="LINE" missed="1" covered="0"/></class>
                <sourcefile name="Local.kt"/><sourcefile name="Effects.kt"/>
                </package></report>""",
                encoding="utf-8",
            )
            removed = prune_jacoco_report(report, [source_root])
            self.assertEqual(removed, {"dev/flint/Effects.kt"})
            tree = ET.parse(report)
            package = tree.find(".//package")
            self.assertEqual(len(package.findall("class")), 2)
            self.assertEqual(package.find("class/counter").get("covered"), "2")
            self.assertEqual([item.get("name") for item in package.findall("sourcefile")], ["Local.kt"])

    def test_scope_patterns_keep_native_cpp_out_of_test_inclusions(self):
        properties = Path("sonar-project.properties").read_text(encoding="utf-8")
        line = next(line for line in properties.splitlines() if line.startswith("sonar.test.inclusions="))
        patterns = line.split("=", 1)[1].split(",")
        self.assertNotIn("**/tests/**", patterns)
        self.assertIn("**/tests/**/*.rs", patterns)
        self.assertIn("**/tests/**/*.py", patterns)
        self.assertFalse(any(pattern.endswith(".cpp") for pattern in patterns))
        exclusions = next(line for line in properties.splitlines() if line.startswith("sonar.test.exclusions="))
        self.assertIn("screenshare/tests/native_file_drop.cpp", exclusions.split("=", 1)[1].split(","))
        sources = next(line for line in properties.splitlines() if line.startswith("sonar.sources="))
        self.assertIn("screenshare/tests/native_file_drop.cpp", sources)
        self.assertNotIn("screenshare/tests/native_file_drop.cpp", next(
            line for line in properties.splitlines() if line.startswith("sonar.exclusions=")
        ))

    def test_sonar_workflow_consumes_resolved_backend_artifact(self):
        workflow = Path(".github/workflows/sonarqube.yml").read_text(encoding="utf-8")
        self.assertIn("Download backend verification artifact", workflow)
        self.assertIn("steps.coverage-artifacts.outputs.backend_run_id", workflow)
        self.assertIn("steps.coverage-artifacts.outputs.backend_artifact_name", workflow)
        self.assertIn("${{ runner.temp }}/backend-verification", workflow)


if __name__ == "__main__":
    unittest.main()
