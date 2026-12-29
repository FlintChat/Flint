import importlib.util
import json
import os
import tempfile
import unittest
from pathlib import Path


def load_merge_gate():
    with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False, encoding="utf-8") as event:
        json.dump({"pull_request": {"head": {"sha": "a" * 40}}}, event)
        event_path = event.name
    os.environ.setdefault("GITHUB_REPOSITORY", "FlintChat/Flint")
    os.environ.setdefault("GITHUB_TOKEN", "test-token")
    os.environ.setdefault("GITHUB_SHA", "a" * 40)
    os.environ["GITHUB_EVENT_PATH"] = event_path
    path = Path(__file__).resolve().parents[2] / ".github/scripts/merge_gate.py"
    spec = importlib.util.spec_from_file_location("merge_gate", path)
    module = importlib.util.module_from_spec(spec)
    assert spec.loader
    spec.loader.exec_module(module)
    return module


gate = load_merge_gate()


class MergeGateTests(unittest.TestCase):
    def test_latest_success_replaces_superseded_failure(self):
        gate.check_runs = lambda: [
            {"id": 10, "name": "evidence-format", "status": "completed", "conclusion": "failure"},
            {"id": 11, "name": "evidence-format", "status": "completed", "conclusion": "success"},
        ]
        self.assertEqual(gate.check(["Test evidence structure"]), {"Test evidence structure": "success"})

    def test_latest_failure_still_fails_closed(self):
        gate.check_runs = lambda: [
            {"id": 20, "name": "evidence-format", "status": "completed", "conclusion": "success"},
            {"id": 21, "name": "evidence-format", "status": "completed", "conclusion": "failure"},
        ]
        self.assertEqual(
            gate.check(["Test evidence structure"]),
            {"Test evidence structure": "failure/failure"},
        )

    def test_latest_selection_is_independent_of_api_order(self):
        runs = [
            {"id": 10, "name": "evidence-format", "status": "completed", "conclusion": "failure"},
            {"id": 11, "name": "evidence-format", "status": "completed", "conclusion": "success"},
        ]
        for ordered in (runs, list(reversed(runs))):
            gate.check_runs = lambda ordered=ordered: ordered
            self.assertEqual(gate.check(["Test evidence structure"]), {"Test evidence structure": "success"})

    def test_missing_expected_check_stays_pending(self):
        gate.check_runs = lambda: [
            {"id": 10, "name": "Android arm64 compile", "status": "completed", "conclusion": "success"}
        ]
        self.assertIn("pending/missing", gate.check(["Android"])["Android"])

    def test_check_runs_are_limited_to_pull_request_suites(self):
        runs = [
            {"id": 10, "check_suite": {"id": 100}, "name": "evidence-format"},
            {"id": 11, "check_suite": {"id": 200}, "name": "evidence-format"},
        ]
        self.assertEqual(gate._filter_pull_request_check_runs(runs, {200}), [runs[1]])

    def test_workflow_runs_filters_at_source_and_paginates(self):
        first_page = [{"head_sha": "head", "event": "pull_request", "id": 1}]
        first_page.extend({"head_sha": "other", "event": "push", "id": index} for index in range(2, 101))
        second_page = [{"head_sha": "head", "event": "pull_request", "id": 101}]
        pages = [first_page, second_page]
        calls = []
        original_api = gate.api
        original_head_sha = gate.HEAD_SHA
        try:
            gate.HEAD_SHA = "head"

            def fake_api(path):
                calls.append(path)
                return {"workflow_runs": pages[len(calls) - 1]}

            gate.api = fake_api
            self.assertEqual([run["id"] for run in gate.workflow_runs()], [1, 101])
        finally:
            gate.api = original_api
            gate.HEAD_SHA = original_head_sha

        self.assertIn("head_sha=head", calls[0])
        self.assertIn("event=pull_request", calls[0])
        self.assertIn("page=2", calls[1])


if __name__ == "__main__":
    unittest.main()
