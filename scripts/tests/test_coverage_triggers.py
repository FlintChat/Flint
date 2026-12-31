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
