"""Offline checks for shard provenance, migration state and test selections."""

from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import run_shards

SHA = "1" * 40


class ShardBoundaryTests(unittest.TestCase):
    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)

    def test_revision_requires_a_clean_workspace_and_a_complete_object_id(self) -> None:
        for output, reason in [
            ([b"short"], "verifiable"),
            ([SHA.encode(), b" M server/file.py"], "clean checkout"),
        ]:
            with (
                self.subTest(reason=reason),
                patch.object(run_shards, "check_output", side_effect=output),
                self.assertRaisesRegex(ValueError, reason),
            ):
                run_shards.git_revision(self.root)
        with patch.object(run_shards, "check_output", side_effect=[(SHA + "\n").encode(), b""]):
            self.assertEqual(run_shards.git_revision(self.root), SHA)

    def test_bom_and_parameterized_names_preserve_junit_identity(self) -> None:
        selection = self.root / "cases.args"
        node = "tests/upload/test_parts.py::Transfers::test_retry[file::2]"
        selection.write_text(f"  {node}  \n", encoding="utf-8-sig")
        [(content, cases)] = run_shards.selections([selection])
        self.assertEqual(content, node + "\n")
        self.assertEqual(cases, {("tests.upload.test_parts.Transfers", "test_retry[file::2]"): 1})

    def test_shards_reject_missing_duplicate_or_overlapping_test_ids(self) -> None:
        first = self.root / "first"
        second = self.root / "second"
        node = "tests/api.py::test_delivery\n"
        first.write_text(node, encoding="utf-8")
        for value in ["", node, node * 2, "tests/api.py::test_other\n" * 2]:
            second.write_text(value, encoding="utf-8")
            with self.subTest(value=value), self.assertRaisesRegex(ValueError, "disjoint"):
                run_shards.selections([first, second])
        with self.assertRaisesRegex(ValueError, "At least one"):
            run_shards.selections([])

    def test_collection_selectors_and_non_test_paths_are_not_individual_cases(self) -> None:
        for value in [
            "tests",
            "tests/api.py",
            "tests/api.py::",
            "../other.py::case",
            "tests/../api.py::case",
            "tests/api.py -k x::case",
            "other.py::case",
        ]:
            with self.subTest(value=value), self.assertRaisesRegex(ValueError, "node IDs"):
                run_shards.case_key(value)

    def test_evidence_writer_never_overwrites_a_previous_process_log(self) -> None:
        log = self.root / "result.log"
        command = [
            sys.executable,
            "-c",
            "import os; print(os.environ['DISABLE_TELEMETRY']); raise SystemExit(7)",
        ]
        self.assertEqual(run_shards.execute(command, self.root, log, 10), 7)
        self.assertEqual(log.read_text(encoding="utf-8").strip(), "1")
        with self.assertRaises(FileExistsError):
            run_shards.execute(command, self.root, log, 10)

    def test_missing_executable_has_a_separate_failure_from_a_deadline(self) -> None:
        failed = self.root / "launch.log"
        self.assertEqual(run_shards.execute([str(self.root / "absent")], self.root, failed, 5), 126)
        self.assertIn("Could not launch command", failed.read_text(encoding="utf-8"))
        timed = self.root / "timeout.log"
        command = [sys.executable, "-c", "import time; time.sleep(20)"]
        self.assertEqual(run_shards.execute(command, self.root, timed, 0.1), 124)
        self.assertIn("exceeded its deadline", timed.read_text(encoding="utf-8"))

    def test_migration_must_be_unique_and_bound_to_the_same_revision(self) -> None:
        evidence = {
            "declared_image_ids": {"backend-test": "suite", "api-test": "api"},
            "image_revisions_by_id": {"api": SHA},
            "configured_images": {"migrate-test": "local:migration"},
        }
        labels = {"com.docker.compose.project": "job", "com.docker.compose.service": "migrate-test"}

        def verify(
            ids: bytes = b"container",
            *,
            exit_code: int = 0,
            project: str = "job",
            image_id: str = "migration",
            revision: str = SHA,
            migration_revision: str = SHA,
        ) -> dict[str, str]:
            container = {
                "Image": image_id,
                "Config": {"Labels": {**labels, "com.docker.compose.project": project}},
                "State": {"Status": "exited", "ExitCode": exit_code},
            }
            image = {
                "Id": "migration",
                "Config": {"Labels": {run_shards.REVISION_LABEL: migration_revision}},
            }
            responses = [ids, json.dumps([container]).encode(), json.dumps([image]).encode()]
            with (
                patch.object(run_shards, "compose_environment", return_value=(evidence, {})),
                patch.object(run_shards, "check_output", side_effect=responses),
            ):
                return run_shards.validate_running_fixture(
                    ["docker", "compose"], self.root, "job", "suite", revision
                )

        self.assertEqual(verify(), {"api-test": "api", "migrate-test": "migration"})
        for ids in [b"", b"one\ntwo"]:
            with (
                self.subTest(ids=ids),
                self.assertRaisesRegex(ValueError, "one completed migration"),
            ):
                verify(ids)
        with self.assertRaisesRegex(ValueError, "api-test image label"):
            verify(revision="2" * 40)
        with self.assertRaisesRegex(ValueError, "completed migrations"):
            verify(exit_code=1)
        with self.assertRaisesRegex(ValueError, "completed migrations"):
            verify(project="foreign")
        with self.assertRaisesRegex(ValueError, "completed migrations"):
            verify(image_id="other")
        with self.assertRaisesRegex(ValueError, "completed migrations"):
            verify(migration_revision="3" * 40)

    def test_pytest_container_requires_matching_name_project_and_service(self) -> None:
        for name, project, service in [
            ("/wrong", "p", "backend-test"),
            ("/run", "other", "backend-test"),
            ("/run", "p", "api-test"),
            ("/run", "p", "backend-test"),
        ]:
            labels = {"com.docker.compose.project": project, "com.docker.compose.service": service}
            item = {"Name": name, "Config": {"Labels": labels}}
            with (
                self.subTest(item=item),
                patch.object(run_shards, "check_output", return_value=json.dumps([item]).encode()),
            ):
                if (name, project, service) == ("/run", "p", "backend-test"):
                    self.assertEqual(
                        run_shards.inspect_pytest_container("run", self.root, "p"), item
                    )
                else:
                    with self.assertRaisesRegex(ValueError, "produced pytest evidence"):
                        run_shards.inspect_pytest_container("run", self.root, "p")
