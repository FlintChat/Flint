"""Offline fixture isolation, stats accounting and CLI validation."""

import io
import json
import subprocess
import sys
import tempfile
import threading
import unittest
from contextlib import redirect_stderr
from pathlib import Path
from unittest.mock import patch

import run_benchmark as runner


class StatsTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)

    def collect(self, *batches):
        done = threading.Event()
        sequence = iter(batches)
        commands = []

        def observe(command, *, cwd, timeout, **kwargs):
            commands.append(command)
            self.assertEqual(cwd, self.root)
            self.assertEqual(timeout, 15)
            batch = next(sequence)
            if len(commands) == len(batches):
                done.set()
            if isinstance(batch, Exception):
                raise batch
            if isinstance(batch, int):
                return subprocess.CompletedProcess(command, batch, b"")
            return subprocess.CompletedProcess(command, 0, batch)

        result = []
        with patch.object(runner.subprocess, "run", side_effect=observe):
            runner.collect_stats(
                self.root, ["api", "worker"], "offline", 0, done, result, self.root
            )
        log = (self.root / "docker-stats.jsonl").read_text(encoding="utf-8")
        error = (self.root / "docker-stats.stderr.txt").read_text(encoding="utf-8")
        return result, [json.loads(row) for row in log.splitlines()], error, commands

    def test_stats_record_complete_batches_with_shared_timestamp_and_local_run_id(self):
        first = b'{"Container":"worker","CPUPerc":"1%"}\n{"Container":"api","run_id":"stale"}'
        second = b'{"Container":"api","CPUPerc":"2%"}\n{"Container":"worker"}'
        with patch.object(runner, "now", side_effect=["first", "second"]):
            result, rows, error, commands = self.collect(first, second)
        self.assertEqual(result, [0, 2])
        self.assertEqual([row["Container"] for row in rows], ["worker", "api", "api", "worker"])
        self.assertEqual(
            [row["observed_utc"] for row in rows], ["first", "first", "second", "second"]
        )
        self.assertEqual({row["run_id"] for row in rows}, {"offline"})
        self.assertEqual(rows[2]["CPUPerc"], "2%")
        self.assertEqual(error, "")
        self.assertEqual(
            commands,
            [["docker", "stats", "--no-stream", "--format", "{{json .}}", "api", "worker"]] * 2,
        )

    def test_duplicate_container_invalidates_a_batch_without_appending_partial_rows(self):
        result, rows, error, _ = self.collect(
            b'{"Container":"api"}\n{"Container":"worker"}',
            b'{"Container":"api"}\n{"Container":"api"}',
        )
        self.assertEqual(result, [1])
        self.assertEqual([row["Container"] for row in rows], ["api", "worker"])
        self.assertIn("every expected fixture container", error)

    def test_malformed_stats_are_diagnostic_only_even_after_a_valid_first_line(self):
        result, rows, error, _ = self.collect(b'{"Container":"api"}\nnot-json')
        self.assertEqual(result, [1])
        self.assertEqual(rows, [])
        self.assertIn("JSONDecodeError", error)

    def test_sampling_timeout_reports_failure_without_claiming_an_empty_success(self):
        result, rows, error, _ = self.collect(subprocess.TimeoutExpired("stats", 15))
        self.assertEqual(result, [1])
        self.assertEqual(rows, [])
        self.assertIn("TimeoutExpired", error)

    def test_sampling_failure_preserves_the_original_process_exit_status(self):
        result, rows, _, _ = self.collect(17)
        self.assertEqual(result, [17])
        self.assertEqual(rows, [])

    def test_existing_samples_are_never_truncated_or_mixed_with_a_retry(self):
        previous = self.root / "docker-stats.jsonl"
        previous.write_text("original", encoding="utf-8")
        with self.assertRaises(FileExistsError):
            self.collect(0)
        self.assertEqual(previous.read_text(encoding="utf-8"), "original")


def isolated_model():
    env = {
        "ORBITCHAT_ENVIRONMENT": "test",
        "ORBITCHAT_DATABASE_URL": "postgresql+asyncpg://fixture@postgres-test:5432/fixture",
        "ORBITCHAT_REDIS_URL": "redis://redis-test:6379/1",
        "ORBITCHAT_MINIO_ENDPOINT": "minio-test:9000",
    }
    services = {
        name: {"networks": {"test": {}}} for name in runner.FIXTURE_SERVICES | {"backend-test"}
    }
    services["api-test"]["environment"] = env.copy()
    services["backend-test"]["environment"] = {**env, "ORBITCHAT_RUN_INTEGRATION": "1"}
    services["postgres-test"]["volumes"] = [{"type": "volume", "source": "data", "target": "/data"}]
    return {
        "name": "offline",
        "networks": {"test": {"name": "offline_test", "internal": True}},
        "volumes": {"data": {"name": "offline_data"}},
        "services": services,
    }


class IsolationTests(unittest.TestCase):
    def test_public_or_privileged_services_are_rejected_before_collection(self):
        for key, value in [
            ("ports", ["8000:8000"]),
            ("privileged", True),
            ("network_mode", "host"),
            ("pid", "host"),
            ("ipc", "host"),
            ("networks", {"test": {}, "outside": {}}),
        ]:
            model = isolated_model()
            model["services"]["api-test"][key] = value
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, "unexposed"):
                runner.validate_test_model(model, "offline")

    def test_foreign_storage_and_external_database_targets_are_rejected(self):
        runner.validate_test_model(isolated_model(), "offline")
        for overrides in [
            {"external": True},
            {"driver": "remote"},
            {"driver_opts": {"type": "nfs"}},
        ]:
            model = isolated_model()
            model["volumes"]["data"].update(overrides)
            with (
                self.subTest(overrides=overrides),
                self.assertRaisesRegex(ValueError, "project-owned"),
            ):
                runner.validate_test_model(model, "offline")
        for field in ("ORBITCHAT_DATABASE_URL", "ORBITCHAT_REDIS_URL", "ORBITCHAT_MINIO_ENDPOINT"):
            model = isolated_model()
            model["services"]["backend-test"]["environment"][field] = "external.invalid:1000"
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "local fixture"):
                runner.validate_test_model(model, "offline")

    def test_approved_windows_mounts_are_canonicalized_without_changing_linux_case(self):
        services = isolated_model()["services"]
        services["backend-test"]["volumes"] = [
            {
                "type": "bind",
                "source": "/run/desktop/mnt/host/C/Work/Contracts",
                "target": "/contracts",
                "read_only": True,
            },
            {"type": "bind", "source": "/srv/Artifacts", "target": "/artifacts"},
        ]
        self.assertEqual(
            runner.benchmark_source_model(services),
            [
                {"source": "c:/work/contracts", "target": "/contracts", "read_only": True},
                {"source": "/srv/Artifacts", "target": "/artifacts", "read_only": False},
            ],
        )
        self.assertEqual(runner.mount_source(r"C:\Work\Contracts"), "c:/work/contracts")
        self.assertEqual(runner.mount_source("/host_mnt/c/Work/Contracts"), "c:/work/contracts")

    def test_probe_rejects_source_overrides_and_undeclared_environment(self):
        for service, override, reason in [
            ("api-test", {"entrypoint": ["alternative"]}, "declared image"),
            ("api-test", {"dns": ["127.0.0.1"]}, "declared image"),
            ("api-test", {"volumes": [{"target": "/app"}]}, "may not mount"),
            ("backend-test", {"command": []}, "declared image"),
            ("backend-test", {"environment": {"PYTHONPATH": "override"}}, "declared image"),
            ("backend-test", {"volumes": [{"type": "bind", "target": "/app"}]}, "unexpected mount"),
        ]:
            services = isolated_model()["services"]
            services[service].update(override)
            with (
                self.subTest(service=service, override=override),
                self.assertRaisesRegex(ValueError, reason),
            ):
                runner.benchmark_source_model(services)

    def test_missing_containers_stop_validation_before_any_image_inspection(self):
        config = json.dumps(isolated_model()).encode()
        with (
            patch.object(runner, "check_output", side_effect=[config, b"", b""]) as commands,
            self.assertRaisesRegex(ValueError, "Start the isolated stack"),
        ):
            runner.compose_environment(Path("offline"), ["compose"], "offline", benchmark=True)
        self.assertEqual(commands.call_count, 3)


class ParameterTests(unittest.TestCase):
    def invoke(self, *options, status=0, failure=None):
        args = [
            "run_benchmark.py",
            "--kind",
            "ws",
            "--project-name",
            "offline",
            "--compose-file",
            "compose.yaml",
            "--output-dir",
            "unused",
            *options,
        ]
        error = io.StringIO()
        with (
            patch.object(sys, "argv", args),
            patch.object(runner, "run", return_value=status, side_effect=failure) as run,
            redirect_stderr(error),
            self.assertRaises(SystemExit) as exit_code,
        ):
            runner.main()
        return exit_code.exception.code, error.getvalue(), run

    def test_invalid_cli_boundaries_stop_before_running_a_probe(self):
        for option, value in [
            ("--operations", "0"),
            ("--repeats", "0"),
            ("--seed-rows", "5"),
            ("--subscribers", "0"),
            ("--subscribers", "9"),
            ("--stats-interval", "0"),
            ("--timeout", "-1"),
        ]:
            with self.subTest(option=option, value=value):
                code, error, run = self.invoke(option, value)
                self.assertEqual(code, 2)
                self.assertIn("positive parameters", error)
                run.assert_not_called()

    def test_valid_boundaries_forward_both_compose_files_and_propagate_exit_status(self):
        code, error, run = self.invoke(
            "--seed-rows", "6", "--subscribers", "8", "--compose-file", "override.yaml", status=1
        )
        self.assertEqual((code, error), (1, ""))
        args = run.call_args.args[0]
        self.assertEqual(args.compose_file, [Path("compose.yaml"), Path("override.yaml")])
        self.assertEqual((args.seed_rows, args.subscribers), (6, 8))

    def test_invalid_workspace_is_reported_as_cli_error(self):
        code, error, _ = self.invoke(failure=ValueError("not a fixture"))
        self.assertEqual(code, 2)
        self.assertIn("not a fixture", error)


class ObservedFixtureTests(unittest.TestCase):
    """Compare declared service identities with recorded local inspect-shaped inputs."""

    def setUp(self):
        self.model = isolated_model()
        self.running = {}
        self.anonymous = "a" * 64
        self.volumes = {
            "offline_data": {
                "Driver": "local",
                "Labels": {
                    "com.docker.compose.project": "offline",
                    "com.docker.compose.volume": "data",
                },
            },
            self.anonymous: {"Driver": "local", "Labels": {"com.docker.volume.anonymous": ""}},
        }
        for name in sorted(runner.FIXTURE_SERVICES):
            service = self.model["services"][name]
            self.running[name] = {
                "Id": name,
                "Name": name,
                "Image": "local-image",
                "Config": {
                    "Labels": {
                        "com.docker.compose.service": name,
                        "com.docker.compose.project": "offline",
                        "com.docker.compose.config-hash": "definition",
                    },
                    "Env": [f"{k}={v}" for k, v in service.get("environment", {}).items()],
                },
                "HostConfig": {"NetworkMode": "offline_test"},
                "Mounts": [],
                "State": {"Running": True},
                "NetworkSettings": {
                    "Networks": {"offline_test": {"Aliases": [name], "IPAddress": "192.0.2.1"}}
                },
            }
        self.running["postgres-test"]["Mounts"] = [
            {"Type": "volume", "Name": "offline_data", "Destination": "/data"}
        ]
        self.running["redis-test"]["Mounts"] = [
            {"Type": "volume", "Name": self.anonymous, "Driver": "local", "Destination": "/cache"}
        ]
        self.network = {
            "Internal": True,
            "Containers": list(self.running),
            "Id": "fixture-network",
            "Labels": {
                "com.docker.compose.project": "offline",
                "com.docker.compose.network": "test",
            },
        }

    def observe(self, command, workspace):
        def encoded(data):
            return json.dumps(data).encode()

        if command[:3] == ["compose", "config", "--format"]:
            return encoded(self.model)
        if command[:3] == ["compose", "config", "--hash"]:
            return "\n".join(f"{key} definition" for key in self.model["services"]).encode()
        if command[:2] == ["compose", "ps"]:
            return "\n".join(self.running).encode()
        if command[:2] == ["docker", "inspect"]:
            return encoded(list(self.running.values()))
        if command[:4] == ["docker", "image", "inspect", "--format"]:
            return b"local-image"
        if command == ["docker", "image", "inspect", "local-image"]:
            return encoded([{"Config": {"Labels": {runner.REVISION_LABEL: "revision"}}}])
        if command[:3] == ["docker", "volume", "inspect"]:
            return encoded([self.volumes[command[3]]])
        if command == ["docker", "network", "inspect", "offline_test"]:
            return encoded([self.network])
        self.fail(f"unexpected operation {command}")

    def validate(self):
        with patch.object(runner, "check_output", side_effect=self.observe):
            return runner.compose_environment(
                Path("offline"), ["compose"], "offline", benchmark=True
            )

    def test_scoped_volume_and_anonymous_cache_allow_matching_fixture_only(self):
        evidence, ids = self.validate()
        self.assertEqual(set(ids), set(self.running))
        self.assertEqual(
            evidence["network_identity"], {"name": "offline_test", "id": "fixture-network"}
        )
        self.assertEqual(evidence["image_revisions_by_id"], {"local-image": "revision"})
        self.assertEqual(evidence["fixture_containers"]["api-test"]["addresses"], ["192.0.2.1"])
        self.assertEqual(evidence["probe_service"]["mounts"], [])
        self.volumes["offline_data"]["Labels"]["com.docker.compose.project"] = "different"
        with self.assertRaisesRegex(ValueError, "not owned"):
            self.validate()

    def test_external_mount_or_named_cache_cannot_be_substituted_for_anonymous_storage(self):
        mount = self.running["redis-test"]["Mounts"][0]
        self.volumes[self.anonymous]["Labels"] = {"owner": "unrelated"}
        with self.assertRaisesRegex(ValueError, "unexpected named volume"):
            self.validate()
        mount["Name"] = "ordinary-volume"
        with self.assertRaisesRegex(ValueError, "unexpected live mount"):
            self.validate()

    def test_changed_mount_target_cannot_satisfy_declared_volume_identity(self):
        self.running["postgres-test"]["Mounts"][0]["Destination"] = "/other"
        with self.assertRaisesRegex(ValueError, "live fixture volume differs"):
            self.validate()

    def test_extra_network_member_and_missing_dependency_each_fail_validation(self):
        self.network["Containers"].append("foreign")
        with self.assertRaisesRegex(ValueError, "internal and exclusive"):
            self.validate()
        self.network["Containers"].pop()
        del self.running["livekit-test"]
        with self.assertRaisesRegex(ValueError, "one running instance"):
            self.validate()

    def test_undeclared_process_or_dns_changes_reject_an_otherwise_matching_image(self):
        api = self.running["api-test"]
        api["Config"]["Cmd"] = ["other"]
        with self.assertRaisesRegex(ValueError, "effective execution"):
            self.validate()
        del api["Config"]["Cmd"]
        api["HostConfig"]["Dns"] = ["192.0.2.7"]
        with self.assertRaisesRegex(ValueError, "effective execution"):
            self.validate()

    def test_foreign_project_or_ambiguous_network_alias_cannot_impersonate_the_test_api(self):
        api = self.running["api-test"]
        labels = api["Config"]["Labels"]
        labels["com.docker.compose.project"] = "elsewhere"
        with self.assertRaisesRegex(ValueError, "expected test stack"):
            self.validate()
        labels["com.docker.compose.project"] = "offline"
        api["NetworkSettings"]["Networks"]["offline_test"]["Aliases"].append("redis-test")
        with self.assertRaisesRegex(ValueError, "network aliases"):
            self.validate()
