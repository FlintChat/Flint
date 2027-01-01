"""Offline decision tests. No Docker socket, real DNS or service access."""

import hashlib
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, call, patch

import watch


class OfflineTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        base = Path(directory.name)
        self.path = base / "ddns-state.json"
        self.enterContext(
            patch.multiple(
                watch,
                BASE=base,
                STATE=self.path,
                HOST="fixture.invalid",
                CONTAINER="test-container",
            )
        )
        self.lookup = self.enterContext(patch.object(watch.socket, "getaddrinfo"))
        self.https = self.enterContext(
            patch.object(watch.http.client, "HTTPSConnection")
        )
        self.process = self.enterContext(patch.object(watch.subprocess, "check_output"))


class ProbeTests(OfflineTests):
    def test_duplicate_answers_identify_one_address_without_storing_plaintext(self):
        ip = "8.8.8.8"
        self.lookup.return_value = [(None, None, None, None, (ip, 9447))] * 2
        self.assertEqual(watch.resolve(), hashlib.sha256(ip.encode()).hexdigest())
        self.lookup.assert_called_once_with(
            "fixture.invalid", 9447, watch.socket.AF_INET, watch.socket.SOCK_STREAM
        )

    def test_unavailable_private_and_conflicting_answers_fail_closed(self):
        for addresses in [[], ["127.0.0.1"], ["10.1.1.1"], ["8.8.8.8", "1.1.1.1"]]:
            with self.subTest(addresses=addresses):
                self.lookup.return_value = [
                    (None, None, None, None, (ip, 9447)) for ip in addresses
                ]
                with self.assertRaisesRegex(ValueError, "unavailable or ambiguous"):
                    watch.resolve()

    def test_live_requires_expected_project_service_and_health(self):
        labels = {
            "com.docker.compose.project": "orbitchat-production",
            "com.docker.compose.service": "livekit",
        }
        state = {"StartedAt": "boot", "Health": {"Status": "healthy"}}
        payload = [{"Config": {"Labels": labels}, "State": state}]
        self.process.return_value = json.dumps(payload)
        self.assertEqual(watch.live(), "boot")
        self.process.assert_called_once_with(
            ["/usr/bin/docker", "inspect", "test-container"],
            stderr=watch.subprocess.STDOUT,
            timeout=12,
            text=True,
        )
        for field in [*labels, "Status"]:
            with self.subTest(field=field):
                target = state["Health"] if field == "Status" else labels
                with patch.dict(target, {field: "unexpected"}):
                    self.process.return_value = json.dumps(payload)
                    with self.assertRaisesRegex(ValueError, "unexpected service"):
                        watch.live()

    def test_latest_startup_record_is_selected_only_inside_boot_window(self):
        start = "2026-12-31T23:59:30+00:00"
        self.process.return_value = "\n".join(
            [
                'starting LiveKit server {"nodeIP":"1.1.1.1"}',
                'starting LiveKit server {"nodeIP":"8.8.8.8"}',
                'unrelated {"nodeIP":"9.9.9.9"}',
            ]
        )
        self.assertEqual(watch.address(start), hashlib.sha256(b"8.8.8.8").hexdigest())
        self.assertEqual(
            self.process.call_args.args[0],
            [
                "/usr/bin/docker",
                "logs",
                "--since",
                start,
                "--until",
                "2027-01-01T00:00:45+00:00",
                "test-container",
            ],
        )

    def test_unusable_latest_record_cannot_fall_back_to_an_earlier_boot(self):
        for logs in [
            "starting LiveKit server",
            'unrelated {"nodeIP":"8.8.8.8"}',
            'starting LiveKit server {"nodeIP":"1.1.1.1"}\nstarting LiveKit server {"nodeIP":"invalid"}',
        ]:
            with self.subTest(logs=logs):
                self.process.return_value = logs
                with self.assertRaises(ValueError):
                    watch.address("2026-12-31T12:00:00+00:00")

    def test_active_call_or_uncertain_database_result_prevents_room_probe(self):
        for answer in ["1", "unknown", ""]:
            with self.subTest(answer=answer):
                self.process.reset_mock()
                self.process.return_value = answer
                self.assertFalse(watch.idle())
                self.process.assert_called_once()

    def test_zero_calls_still_requires_explicit_room_idle_response(self):
        for reply, expected in [("busy", False), ("", False), ("idle\n", True)]:
            with self.subTest(reply=reply):
                self.process.side_effect = ["0\n", reply]
                self.assertEqual(watch.idle(), expected)

    def test_endpoint_closes_on_success_redirect_and_server_error(self):
        for status in [200, 302, 503]:
            with self.subTest(status=status):
                self.https.reset_mock()
                connection = self.https.return_value
                connection.getresponse.return_value.status = status
                if status == 200:
                    watch.check_endpoint()
                else:
                    with self.assertRaisesRegex(ValueError, "endpoint unavailable"):
                        watch.check_endpoint()
                self.https.assert_called_once_with("fixture.invalid", 9447, timeout=6)
                connection.request.assert_called_once_with("GET", "/")
                connection.close.assert_called_once_with()

    def test_endpoint_closes_and_propagates_request_failure(self):
        connection = self.https.return_value
        connection.request.side_effect = TimeoutError("fixture timeout")
        with self.assertRaisesRegex(TimeoutError, "fixture timeout"):
            watch.check_endpoint()
        connection.close.assert_called_once_with()


class StorageTests(OfflineTests):
    def test_atomic_replacement_keeps_last_state_on_failure_and_can_retry(self):
        initial = {"started": "old", "verified": "old"}
        pending = {"started": "new", "pending": "target"}
        watch.persist(initial)
        with patch.object(watch.os, "replace", side_effect=PermissionError):
            with self.assertRaises(PermissionError):
                watch.persist(pending)
        self.assertEqual(json.loads(self.path.read_text()), initial)
        watch.persist(pending)
        self.assertEqual(json.loads(self.path.read_text()), pending)
        self.assertFalse(self.path.with_suffix(".tmp").exists())

    def test_main_locks_before_reading_and_forwards_saved_state(self):
        previous = {"attempt": 4900, "started": "old"}
        watch.persist(previous)
        with (
            patch.object(watch.os, "umask") as mask,
            patch.object(watch.fcntl, "flock") as lock,
            patch.object(watch, "with_lock") as decide,
        ):
            watch.main(apply=True)
        mask.assert_called_once_with(0o077)
        handle, flags = lock.call_args.args
        self.assertEqual(flags, watch.fcntl.LOCK_EX | watch.fcntl.LOCK_NB)
        self.assertEqual(Path(handle.name), watch.BASE / "ddns.lock")
        self.assertTrue(handle.closed)
        decide.assert_called_once_with(previous, True)

    def test_contended_lock_prevents_even_reading_corrupt_state(self):
        self.path.write_text("invalid")
        with (
            patch.object(watch.os, "umask"),
            patch.object(watch.fcntl, "flock", side_effect=BlockingIOError),
            self.assertRaises(BlockingIOError),
        ):
            watch.main(apply=True)
        self.process.assert_not_called()
        self.lookup.assert_not_called()

    def test_first_run_is_check_only_and_missing_state_is_empty(self):
        with (
            patch.object(watch.os, "umask"),
            patch.object(watch.fcntl, "flock"),
            patch.object(watch, "with_lock") as decide,
        ):
            watch.main()
        decide.assert_called_once_with({}, False)
        self.assertFalse(self.path.exists())


class RefreshTests(OfflineTests):
    def setUp(self):
        super().setUp()
        self.state = {}
        self.now = 5000
        self.clock = Mock()
        self.clock.time.side_effect = lambda: self.now
        patches = patch.multiple(
            watch,
            live=Mock(return_value="boot"),
            resolve=Mock(return_value="dns"),
            address=Mock(return_value="old"),
            idle=Mock(return_value=True),
            docker=Mock(),
            time=self.clock,
            check_endpoint=Mock(),
            persist=Mock(),
        )
        patches.start()
        self.addCleanup(patches.stop)

    def check(self, seconds=120):
        self.now += seconds
        watch.with_lock(self.state, True)

    def test_change_needs_two_observations_and_idle(self):
        self.check()
        self.check(10)
        watch.docker.assert_not_called()
        watch.idle.return_value = False
        self.check()
        watch.docker.assert_not_called()
        watch.idle.return_value = True
        watch.live.side_effect = ["boot", "boot", "fresh"]
        watch.address.return_value = "dns"
        self.check()
        watch.live.side_effect = None
        watch.live.return_value = "fresh"
        self.check()
        watch.docker.assert_called_once_with(
            "restart", "--timeout", "30", watch.CONTAINER, timeout=50
        )

    def test_transient_and_second_change(self):
        self.check()
        watch.resolve.return_value = "old"
        self.check()
        watch.resolve.return_value = "third"
        self.check()
        watch.docker.assert_not_called()

    def test_cooldown(self):
        self.check()
        self.state["attempt"] = self.now
        self.check()
        watch.docker.assert_not_called()

    def test_probe_failure(self):
        self.check()
        watch.check_endpoint.side_effect = OSError
        with self.assertRaises(OSError):
            self.check()
        watch.docker.assert_not_called()

    def test_check_only(self):
        self.check()
        self.now += 300
        watch.with_lock(self.state, False)
        watch.docker.assert_not_called()

    def test_race_with_container_restart(self):
        self.check()
        watch.live.side_effect = ["boot", "changed"]
        self.check()
        watch.docker.assert_not_called()

    def test_missing_dns(self):
        watch.resolve.side_effect = OSError
        with self.assertRaises(OSError):
            self.check()
        watch.docker.assert_not_called()

    def test_new_target_resets_the_confirmation_window(self):
        self.check()
        watch.resolve.return_value = "third"
        self.check(30)
        self.assertEqual(self.state["first"], self.now)
        self.check(29)
        watch.check_endpoint.assert_not_called()
        watch.idle.return_value = False
        self.check(1)
        watch.check_endpoint.assert_called_once_with()
        watch.docker.assert_not_called()

    def test_dns_changes_between_endpoint_probe_and_restart(self):
        self.check()
        watch.resolve.side_effect = ["dns", "changed"]
        self.check(30)
        watch.idle.assert_called_once_with()
        self.assertNotIn("attempt", self.state)
        watch.docker.assert_not_called()

    def test_failed_attempt_cools_down_until_exact_retry_boundary(self):
        self.check()
        watch.docker.side_effect = TimeoutError("restart timeout")
        with self.assertRaises(TimeoutError):
            self.check(30)
        self.assertEqual(self.state["attempt"], self.now)
        self.check(1799)
        watch.docker.assert_called_once()
        with self.assertRaises(TimeoutError):
            self.check(1)
        self.assertEqual(watch.docker.call_count, 2)
        self.assertEqual(self.state["attempt"], self.now)
        self.assertNotIn("verified", self.state)

    def test_failure_to_persist_attempt_prevents_restart(self):
        self.check()
        watch.persist.side_effect = OSError("disk full")
        with self.assertRaisesRegex(OSError, "disk full"):
            self.check(30)
        watch.docker.assert_not_called()

    def test_startup_health_delay_and_old_boot_precede_verification(self):
        self.check()
        states = []
        watch.persist.side_effect = lambda state: states.append(state.copy())
        watch.live.side_effect = ["boot", "boot", ValueError("starting"), "boot", "new"]
        watch.address.return_value = "dns"
        self.check(30)
        self.assertEqual(self.clock.sleep.call_args_list, [call(1)] * 3)
        self.assertEqual(len(states), 3)
        attempt, refreshed, verified = states
        self.assertEqual(attempt["started"], "boot")
        self.assertEqual(attempt["attempt"], self.now)
        self.assertEqual(refreshed["started"], "new")
        self.assertNotIn("verified", refreshed)
        self.assertEqual(verified["verified"], "new")
        self.assertIsNone(verified["pending"])

    def test_unhealthy_restart_has_bounded_polling_and_keeps_cooldown(self):
        self.check()
        watch.live.side_effect = ["boot", "boot"] + [ValueError("not healthy")] * 30
        with self.assertRaisesRegex(RuntimeError, "unhealthy after restart"):
            self.check(30)
        self.assertEqual(self.clock.sleep.call_count, 30)
        self.assertEqual(self.state["started"], "boot")
        self.assertNotIn("verified", self.state)
        self.assertEqual(self.state["attempt"], self.now)
        watch.docker.assert_called_once()

    def test_unconfirmed_mapping_is_verified_later_without_second_restart(self):
        self.check()
        watch.live.side_effect = ["boot", "boot", "new"]
        watch.address.return_value = "stale"
        with self.assertRaisesRegex(RuntimeError, "STUN mismatch"):
            self.check(30)
        self.assertEqual(self.state["pending"], "dns")
        self.assertEqual(self.state["started"], "new")
        self.assertNotIn("verified", self.state)
        watch.live.side_effect = None
        watch.live.return_value = "new"
        watch.resolve.return_value = "stale"
        self.check()
        self.assertEqual(self.state["verified"], "new")
        self.assertIsNone(self.state["pending"])
        watch.docker.assert_called_once()

    def test_verified_unchanged_boot_avoids_logs_and_redundant_writes(self):
        self.path.write_text("{}")
        self.state.update(started="boot", advertised="dns", verified="boot")
        self.check()
        watch.address.assert_not_called()
        watch.persist.assert_not_called()
        watch.docker.assert_not_called()
