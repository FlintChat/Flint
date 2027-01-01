import os
import shutil
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path


class SonarCFamilyScopeTests(unittest.TestCase):
    def test_workflow_validates_base_and_uses_endpoint_diff_for_push(self):
        workflow = Path(".github/workflows/sonarqube.yml").read_text(encoding="utf-8")
        self.assertIn('git cat-file -e "${BASE_SHA}^{commit}"', workflow)
        self.assertIn('git diff --name-only "${BASE_SHA}...${ANALYSIS_SHA}"', workflow)
        self.assertIn('git diff --name-only "${BASE_SHA}..${ANALYSIS_SHA}"', workflow)
        self.assertIn("else\n            changed_cpp=true", workflow)


    def test_native_coverage_is_independent_of_compile_database_selection(self):
        workflow = Path(".github/workflows/sonarqube.yml").read_text(encoding="utf-8")
        step = workflow.split("id: scanner-args", 1)[1].split("run: |", 1)[1].split("          main_bins=", 1)[0]
        with tempfile.TemporaryDirectory() as tmp:
            reports = Path(tmp, ".sonar")
            (reports / "jacoco").mkdir(parents=True)
            (reports / "native-file-drop.llvm-cov.txt").write_text("native_file_drop.cpp:\n")
            (reports / "compile_commands.json").write_text("[]")
            for filename, use_database in [("server/api.py", False), ("screenshare/tests/native_file_drop.cpp", True)]:
                with self.subTest(filename=filename):
                    env = dict(os.environ, GITHUB_EVENT_NAME="push", BASE_SHA="a"*40, ANALYSIS_SHA="b"*40,
                               FILES=filename)
                    script = 'set -eu\ngit() { if [ "$1" = diff ]; then echo "$FILES"; fi; }\n'
                    script += textwrap.dedent(step) + '\necho "$extra"'
                    args = subprocess.check_output([shutil.which("bash"), "-c", script],
                                                   cwd=tmp, env=env, text=True).split()
                    self.assertIn("-Dsonar.cfamily.llvm-cov.reportPath=.sonar/native-file-drop.llvm-cov.txt", args)
                    self.assertEqual("-Dsonar.cfamily.compile-commands=.sonar/compile_commands.json" in args, use_database)


if __name__ == "__main__":
    unittest.main()
