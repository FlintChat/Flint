import re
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
            self.assertIn(branch_line, text)
            self.assertRegex(text, r"push:\s*\n\s*branches: \[main")
            self.assertIn("sonar-project.properties", text)


if __name__ == "__main__":
    unittest.main()
