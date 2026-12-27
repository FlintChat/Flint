"""Keep the temporary Pillow advisory exception narrow and reviewable."""

from __future__ import annotations

import unittest
from pathlib import Path

SERVER_ROOT = Path(__file__).resolve().parents[2]
REPOSITORY_ROOT = SERVER_ROOT.parent


class PillowAdvisoryTests(unittest.TestCase):
    def test_production_code_does_not_use_imagemath(self) -> None:
        production = SERVER_ROOT / "src"
        offenders = [
            str(path.relative_to(REPOSITORY_ROOT))
            for path in production.rglob("*.py")
            if "ImageMath" in path.read_text(encoding="utf-8")
        ]
        self.assertEqual(offenders, [])

    def test_audit_exception_is_single_and_explicit(self) -> None:
        workflow = (REPOSITORY_ROOT / ".github/workflows/backend.yml").read_text(encoding="utf-8")
        self.assertEqual(workflow.count("--ignore-vuln"), 1)
        self.assertIn("--ignore-vuln CVE-2026-137940", workflow)
        self.assertIn(
            "remove this exception once a fixed Pillow release resolves in uv.lock",
            workflow,
        )

    def test_documentation_names_the_advisory_and_removal_trigger(self) -> None:
        readme = (SERVER_ROOT / "README.md").read_text(encoding="utf-8")
        self.assertIn("GHSA-rr9w-vmjp-9cg9", readme)
        self.assertIn("Remove it", readme)
        self.assertIn("uv.lock", readme)


if __name__ == "__main__":
    unittest.main()
