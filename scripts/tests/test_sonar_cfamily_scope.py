import unittest
from pathlib import Path


class SonarCFamilyScopeTests(unittest.TestCase):
    def test_workflow_validates_base_and_uses_endpoint_diff_for_push(self):
        workflow = Path(".github/workflows/sonarqube.yml").read_text(encoding="utf-8")
        self.assertIn('git cat-file -e "${BASE_SHA}^{commit}"', workflow)
        self.assertIn('git diff --name-only "${BASE_SHA}...${ANALYSIS_SHA}"', workflow)
        self.assertIn('git diff --name-only "${BASE_SHA}..${ANALYSIS_SHA}"', workflow)
        self.assertIn("else\n            changed_cpp=true", workflow)


if __name__ == "__main__":
    unittest.main()
