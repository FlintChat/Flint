import json
import runpy
import sys
import tempfile
import unittest
from pathlib import Path
import xml.etree.ElementTree as ET
from unittest.mock import patch

from scripts.sonar_coverage_helpers import (
    _validated_path,
    filter_compile_commands,
    main,
    prune_jacoco_report,
    prune_jacoco_reports,
)


class SonarCoverageHelperTests(unittest.TestCase):
    def test_cli_maps_java_and_kotlin_in_both_variants_without_mixing_counters(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for folder, filename in (("java", "Update.java"), ("kotlin", "Model.kt")):
                package = root / folder / "dev/flint"
                package.mkdir(parents=True)
                (package / filename).touch()
            # A matching basename in a different package must not retain an external class.
            (root / "java/dev/flint/Foreign.java").touch()
            reports = [root / "debug.xml", root / "release.xml"]
            for hits, report in enumerate(reports):
                report.write_text(f"""<report><package name="dev/flint">
                    <class name="dev/flint/Update" sourcefilename="Update.java"/>
                    <class name="dev/flint/Model$Job" sourcefilename="Model.kt"/>
                    <sourcefile name="Model.kt"><line nr="4" ci="{hits}" mi="{1-hits}"/></sourcefile>
                    </package><package name="foreign"><class name="foreign/Foreign" sourcefilename="Foreign.java"/>
                    <sourcefile name="Foreign.java"/></package></report>""", encoding="utf-8")
            helper = Path(__file__).resolve().parents[1] / "sonar_coverage_helpers.py"
            argv = [str(helper), "prune-jacoco", "--source-root", str(root / "java"),
                    "--source-root", str(root / "kotlin"), *map(str, reports)]
            with patch.object(sys, "argv", argv), self.assertRaises(SystemExit) as result:
                runpy.run_path(argv[0], run_name="__main__")
            self.assertEqual(result.exception.code, 0)
            for hits, report in enumerate(reports):
                tree = ET.parse(report)
                self.assertEqual([e.get("sourcefilename") for e in tree.findall(".//class")],
                                 ["Update.java", "Model.kt"])
                self.assertEqual([e.get("name") for e in tree.findall(".//sourcefile")], ["Model.kt"])
                self.assertEqual(tree.find(".//line").attrib, {"nr": "4", "ci": str(hits), "mi": str(1-hits)})

    def test_compile_database_keeps_driver_and_drops_internal_cc1(self):
        driver = {
            "arguments": [
                "clang++-21",
                "-c",
                "-fprofile-instr-generate=/tmp/a.profraw",
                "-fcoverage-mapping",
                "-o",
                "/tmp/a.so",
                "native_file_drop.cpp",
            ]
        }
        internal = {"arguments": ["clang", "-cc1", "-triple", "x86_64"]}
        second_driver = {"arguments": ["clang++-21", "-c", "other.cpp"]}
        filtered = filter_compile_commands([driver, second_driver, internal])
        self.assertEqual(len(filtered), 2)
        self.assertEqual(filtered[0]["arguments"], ["clang++-21", "-c", "native_file_drop.cpp"])
        self.assertEqual(filtered[1]["arguments"], ["clang++-21", "-c", "other.cpp"])

    def test_compile_database_rejects_internal_only_database(self):
        with self.assertRaises(ValueError):
            filter_compile_commands([{"arguments": ["clang", "-cc1"]}])

    def test_cli_rejects_traversal_and_writes_validated_output(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            input_path = root / "compile.json"
            output_path = root / "filtered.json"
            input_path.write_text(json.dumps([{"arguments": ["clang++", "-c", "x.cpp"]}]), encoding="utf-8")
            with self.assertRaises(ValueError):
                _validated_path(Path("..") / "outside.json", must_exist=False)
            with patch.object(
                sys,
                "argv",
                ["sonar_coverage_helpers", "filter-compile-commands", str(input_path), str(output_path)],
            ):
                self.assertEqual(main(), 0)
            self.assertIn("clang++", output_path.read_text(encoding="utf-8"))

    def test_cli_refuses_in_place_compilation_database_and_keeps_raw_evidence(self):
        with tempfile.TemporaryDirectory() as tmp:
            raw = Path(tmp) / "compile_commands.json"
            content = '[{"arguments":["clang++","-c","drop.cpp","-o","drop.o"]}]'
            raw.write_text(content, encoding="utf-8")
            with patch.object(sys, "argv", ["helper", "filter-compile-commands", str(raw), str(raw)]):
                with self.assertRaisesRegex(ValueError, "must be different"):
                    main()
            self.assertEqual(raw.read_text(encoding="utf-8"), content)

    def test_cli_invalid_second_report_prevents_partial_jacoco_rewrite(self):
        with tempfile.TemporaryDirectory() as tmp:
            source = Path(tmp)
            report = source / "first.xml"
            content = '<report><package name="external"><sourcefile name="Unknown.kt"/></package></report>'
            report.write_text(content, encoding="utf-8")
            argv = ["helper", "prune-jacoco", "--source-root", tmp, str(report), tmp]
            with patch.object(sys, "argv", argv):
                with self.assertRaisesRegex(ValueError, "regular file"):
                    main()
            self.assertEqual(report.read_text(encoding="utf-8"), content)

    def test_cli_prunes_jacoco_with_validated_directory_root(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source_root = root / "src"
            source_root.mkdir()
            report = root / "jacoco.xml"
            report.write_text(
                '<report><package name="external"><class name="Missing" sourcefilename="Missing.kt"/></package></report>',
                encoding="utf-8",
            )
            with patch.object(
                sys,
                "argv",
                [
                    "sonar_coverage_helpers",
                    "prune-jacoco",
                    "--source-root",
                    str(source_root),
                    str(report),
                ],
            ):
                self.assertEqual(main(), 0)
            self.assertNotIn("Missing", report.read_text(encoding="utf-8"))

    def test_compile_database_removes_clang_internal_plugin_and_output_flags(self):
        entry = {
            "arguments": [
                "clang++-21", "-Xclang", "-load", "-Xclang", "plugin.so",
                "-fprofile-instr-generate=/tmp/a.profraw", "-fcoverage-mapping",
                "-MF", "/tmp/a.d", "-o", "/tmp/a.o", "-std=c++20",
                "native_file_drop.cpp",
            ]
        }
        filtered = filter_compile_commands([entry])
        self.assertEqual(
            filtered[0]["arguments"], ["clang++-21", "-std=c++20", "native_file_drop.cpp"]
        )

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

    def test_coverage_helpers_are_in_the_configured_source_scope(self):
        properties = Path("sonar-project.properties").read_text(encoding="utf-8")
        source_line = next(line for line in properties.splitlines() if line.startswith("sonar.sources="))
        sources = set(source_line.split("=", 1)[1].split(","))
        self.assertIn("scripts/sonar_coverage_helpers.py", sources)
        self.assertIn(".github/scripts/release_gate.py", sources)


if __name__ == "__main__":
    unittest.main()
