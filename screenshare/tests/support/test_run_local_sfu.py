import base64
import hashlib
import hmac
import json
import subprocess
import unittest
from unittest.mock import patch

import run_local_sfu as sfu


def decode(part):
    return json.loads(base64.urlsafe_b64decode(part + "=" * (-len(part) % 4)))


class LocalSfuTest(unittest.TestCase):
    def test_tokens_are_short_lived_and_scoped_to_distinct_participants_in_one_room(self):
        tokens = sfu.grants("test-secret", "test-room", 100)
        self.assertEqual(set(tokens), {"sender", "receiver"})
        subjects = set()
        for token in tokens.values():
            header, claims, signature = token.split(".")
            self.assertEqual(decode(header)["alg"], "HS256")
            expected = hmac.new(b"test-secret", f"{header}.{claims}".encode(), hashlib.sha256).digest()
            self.assertEqual(base64.urlsafe_b64decode(signature + "="), expected)
            payload = decode(claims)
            subjects.add(payload["sub"])
            self.assertLessEqual(payload["nbf"], 100)
            self.assertTrue(100 < payload["exp"] <= 700)
            self.assertEqual(payload["video"], {
                "room": "test-room", "roomJoin": True, "canPublish": True, "canSubscribe": True
            })
        self.assertEqual(len(subjects), 2)

    def test_exact_filters_exclude_other_ignored_devices_and_preserve_existing_profiles(self):
        for coverage in (True, False):
            cmd = sfu.command(coverage, sfu.CASES[0])
            self.assertEqual(cmd[cmd.index("--") + 1:], [
                "--ignored", "--exact", "--test-threads=1", "--format=pretty",
                "rtc::remote_video_ownership_tests::live_audio_settings_keep_the_same_room_and_mute",
            ])
            self.assertIn("--lib", cmd)
            self.assertIn("--locked", cmd)
            self.assertIn("synthetic-media-tests", cmd)
            if coverage:
                self.assertIn("--no-report", cmd)
                self.assertNotIn("--no-clean", cmd)  # implied by --no-report; explicit flag conflicts
            else:
                self.assertEqual(cmd[2], "test")

    def test_codec_case_only_runs_the_device_free_video_target(self):
        cmd = sfu.command(True, "synthetic_video_is_encoded_and_decoded_with_requested_codec")
        self.assertEqual(cmd[cmd.index("--test") + 1], "native-video")
        self.assertNotIn("--lib", cmd)
        self.assertIn("--exact", cmd)
        env = sfu.environment(12345, "owned-grants")
        self.assertEqual(env["ORBITCHAT_TEST_CODEC"], "h264")
        self.assertEqual(env["ORBITCHAT_TEST_FPS"], "30")

    def test_share_lifecycle_uses_only_the_owned_synthetic_session(self):
        cmd = sfu.command(True, "synthetic_video_replacement_survives_stale_stop_and_releases_receiver")
        self.assertEqual(cmd[cmd.index("--test") + 1], "synthetic_session")
        self.assertIn("--ignored", cmd)
        self.assertIn("--exact", cmd)
        self.assertNotIn("--lib", cmd)

    def test_zero_or_partial_success_is_not_evidence_of_a_complete_run(self):
        for lines in ("", "test result: ok. 0 passed", f"test {sfu.CASES[0]} ... ok"):
            with self.assertRaises(RuntimeError):
                sfu.confirm(lines, sfu.CASES[1])
        sfu.confirm(f"test {sfu.CASES[1]} ... native log\nok\ntest result: ok. 1 passed; 0 failed", sfu.CASES[1])

    @patch("run_local_sfu.os.getuid", create=True, new=lambda: 1001)
    @patch("run_local_sfu.os.getgid", create=True, new=lambda: 1001)
    @patch("run_local_sfu.docker")
    def test_unhealthy_sfu_is_removed_before_its_internal_network(self, docker):
        with patch("run_local_sfu.wait_ready", side_effect=TimeoutError), self.assertRaises(TimeoutError):
            with sfu.server("/owned/fixture.yaml", "fixture-only"):
                self.fail("unhealthy server accepted")
        create, run, start, remove, drop = [call.args for call in docker.call_args_list]
        self.assertIn("--internal", create)
        self.assertIn(sfu.IMAGE, run)
        self.assertEqual(run[run.index("--env") + 1], "LIVEKIT_KEYS")
        self.assertNotIn("fixture-only", " ".join(run))
        self.assertEqual(docker.call_args_list[1].kwargs["env"]["LIVEKIT_KEYS"], "flint-ci: fixture-only")
        import ipaddress
        network = ipaddress.IPv4Network(create[create.index("--subnet") + 1])
        self.assertTrue(network.is_private)
        self.assertEqual(run[run.index("--ip") + 1], str(network[2]))
        self.assertIn("1001:1001", run)
        self.assertEqual(start, ("start", run[run.index("--name") + 1]))
        self.assertNotIn("-p", run)
        self.assertNotIn("--privileged", run)
        self.assertIn("no-new-privileges:true", run)
        self.assertEqual(remove, ("rm", "-f", run[run.index("--name") + 1]))
        self.assertEqual(drop, ("network", "rm", create[-1]))

    @patch("run_local_sfu.docker", side_effect=subprocess.CalledProcessError(1, ["docker"]))
    def test_failed_network_creation_never_deletes_foreign_resources(self, docker):
        with self.assertRaises(subprocess.CalledProcessError):
            with sfu.server("/owned/fixture.yaml", "fixture-only"):
                self.fail("failed network creation ignored")
        docker.assert_called_once()

    def test_network_retries_only_address_collisions_and_is_bounded(self):
        overlap = subprocess.CalledProcessError(
            1, ["docker"], stderr=b"Pool overlaps with other one on this address space")
        with patch("run_local_sfu.docker", side_effect=[overlap, None]) as create:
            address = sfu.create_network("owned")
            self.assertEqual(create.call_count, 2)
            self.assertTrue(address.startswith("10."))
        with patch("run_local_sfu.docker", side_effect=overlap) as create:
            with self.assertRaises(subprocess.CalledProcessError):
                sfu.create_network("owned")
            self.assertEqual(create.call_count, 3)

    def test_scoped_environment_redacts_host_devices_and_limits_ci_credentials(self):
        with patch.dict("os.environ", {"GITHUB_TOKEN": "private", "DISPLAY": ":1",
                                      "RUST_LOG": "trace", "PULSE_SERVER": "untrusted",
                                      "CC": "clang-21", "PATH": "/bin"}, clear=True):
            env = sfu.environment(12345, "/private/grants")
        for variable in ("GITHUB_TOKEN", "DISPLAY", "RUST_LOG", "PULSE_SERVER"):
            self.assertNotIn(variable, env)
        self.assertEqual(env["CC"], "clang-21")
        self.assertEqual(env["ORBITCHAT_TEST_LIVEKIT_URL"], "ws://127.0.0.1:12345")
        self.assertEqual(env["ORBITCHAT_TEST_MEDIA_TOKENS"], "/private/grants")
        self.assertEqual(env["SCREENSHARE_TEST_DISPOSABLE"], "1")

    @patch("run_local_sfu.select.select")
    @patch("run_local_sfu.socket.create_connection")
    def test_relay_transports_both_directions_and_stops_at_eof(self, connect, ready):
        from unittest.mock import Mock

        client = Mock()
        upstream = connect.return_value.__enter__.return_value
        ready.side_effect = [([client, upstream], [], []), ([client], [], [])]
        client.recv.side_effect = [b"offer", b""]
        upstream.recv.return_value = b"answer"
        sfu.SignalRelay(client, ("127.0.0.1", 50000), Mock(media_ip="10.1.1.2"))
        connect.assert_called_once_with(("10.1.1.2", 7880), timeout=5)
        upstream.sendall.assert_called_once_with(b"offer")
        client.sendall.assert_called_once_with(b"answer")

    @patch("run_local_sfu.threading.Thread")
    @patch("run_local_sfu.socketserver.ThreadingTCPServer")
    @patch("run_local_sfu.server")
    @patch("run_local_sfu.subprocess.run")
    def test_failure_redacts_credentials_and_releases_owned_resources(self, cargo, server, tcp, thread):
        from contextlib import redirect_stdout
        import io
        from pathlib import Path

        relay = tcp.return_value.__enter__.return_value
        relay.server_address = ("127.0.0.1", 58000)
        paths = []

        def failure(cmd, **kwargs):
            path = Path(kwargs["env"]["ORBITCHAT_TEST_MEDIA_TOKENS"])
            paths.append(path)
            config, issuer = server.call_args.args
            self.assertNotIn(issuer, config.read_text())
            self.assertNotIn(issuer, kwargs["env"].values())
            token = json.loads(path.read_text())["sender"]
            self.assertNotIn(token, cmd)
            return subprocess.CompletedProcess(cmd, 101, "failed: " + token)

        cargo.side_effect = failure
        output = io.StringIO()
        with redirect_stdout(output), self.assertRaises(subprocess.CalledProcessError):
            sfu.run(True)
        self.assertEqual(output.getvalue().strip(), f"{sfu.CASES[0]} failed (exit 101, panics 0)")
        self.assertFalse(paths[0].exists())
        tcp.assert_called_once_with(("127.0.0.1", 0), sfu.SignalRelay)
        relay.shutdown.assert_called_once()
        thread.return_value.join.assert_called_once()
        server.return_value.__exit__.assert_called_once()

    @patch("run_local_sfu.threading.Thread")
    @patch("run_local_sfu.socketserver.ThreadingTCPServer")
    @patch("run_local_sfu.server")
    @patch("run_local_sfu.subprocess.run")
    def test_each_case_has_its_own_room_and_uses_the_same_issuer(self, cargo, server, tcp, thread):
        from pathlib import Path

        tcp.return_value.__enter__.return_value.server_address = ("127.0.0.1", 58000)
        rooms = set()

        def run_case(cmd, **kwargs):
            tokens = json.loads(Path(kwargs["env"]["ORBITCHAT_TEST_MEDIA_TOKENS"]).read_text())
            claims = [decode(token.split(".")[1]) for token in tokens.values()]
            self.assertEqual({claim["iss"] for claim in claims}, {"flint-ci"})
            room = {claim["video"]["room"] for claim in claims}
            self.assertEqual(len(room), 1)
            rooms.update(room)
            self.assertEqual(kwargs["stderr"], subprocess.STDOUT)
            return subprocess.CompletedProcess(cmd, 0, f"test {cmd[-1]} ... ok\ntest result: ok. 1 passed; 0 failed")

        cargo.side_effect = run_case
        with patch("builtins.print"):
            sfu.run(True)
        self.assertEqual(len(rooms), 4)
        self.assertEqual([call.args[0][-1] for call in cargo.call_args_list], [
            "rtc::remote_video_ownership_tests::live_audio_settings_keep_the_same_room_and_mute",
            "rtc::remote_video_ownership_tests::unsubscribing_previous_track_keeps_replacement_video",
            "synthetic_video_is_encoded_and_decoded_with_requested_codec",
            "synthetic_video_replacement_survives_stale_stop_and_releases_receiver",
        ])
