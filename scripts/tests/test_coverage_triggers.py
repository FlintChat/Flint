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
            self.assertIn("sonar-project.properties", push)

    def test_push_scope_check_does_not_accept_pull_request_only_property(self):
        text = Path(".github/workflows/android.yml").read_text(encoding="utf-8")
        push = text.split("\n  push:\n", 1)[1].split("\n  workflow_dispatch:", 1)[0]
        without_property = push.replace('      - "sonar-project.properties"\n', "")
        self.assertNotIn("sonar-project.properties", without_property)
        without_main = push.replace("branches: [main, integration]", "branches: [integration]")
        self.assertNotIn("branches: [main, integration]", without_main)


if __name__ == "__main__":
    unittest.main()
