import io
import os
from pathlib import Path
import subprocess
import tempfile
import threading
import unittest
from unittest.mock import Mock, patch

import run_local_pulse as pulse


class LocalPulseTest(unittest.TestCase):
    def test_isolation_changes_home_but_preserves_cargo_and_rustup(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            host = {"USERPROFILE": str(root.parent), "HOME": str(root.parent), "PATH": "/bin", "PULSE_SERVER": "unix:/run/host",
                    "DBUS_SESSION_BUS_ADDRESS": "host", "DISPLAY": ":1", "CARGO_HOME": "/cache/cargo",
                    "CARGO_PROFILE_DEV_DEBUG": "0", "CC": "clang-21"}
            with patch.dict(os.environ, host, clear=True):
                env = pulse.environment(root)
            self.assertEqual(env["CARGO_HOME"], "/cache/cargo")
            self.assertEqual(env["RUSTUP_HOME"], str(root.parent / ".rustup"))
            self.assertEqual(env["HOME"], directory)
            self.assertEqual(env["XDG_RUNTIME_DIR"], directory)
            self.assertEqual(env["CARGO_PROFILE_DEV_DEBUG"], "0")
            self.assertEqual(env["CC"], "clang-21")
            self.assertNotIn("DISPLAY", env)
            self.assertNotIn("DBUS_SESSION_BUS_ADDRESS", env)
            self.assertEqual(env["PULSE_SERVER"], "unix:" + str(root / "pulse.sock"))
            client = Path(env["PULSE_CLIENTCONFIG"]).read_text()
            self.assertIn("autospawn = no", client)
            self.assertIn("default-server = " + env["PULSE_SERVER"], client)

    def test_fixture_has_no_hardware_discovery_or_network_listener(self):
        for case in pulse.CASES:
            config = pulse.configuration(Path("/tmp/flint-owned-audio-example"), case)
            modules = [line.split()[1] for line in config.splitlines() if line.startswith("load-module ")]
            self.assertEqual(set(modules) - {"module-null-sink", "module-native-protocol-unix",
                                             "module-sine-source"}, set())
            self.assertEqual(modules.count("module-native-protocol-unix"), 1)
            self.assertEqual(modules.count("module-null-sink"), 2 if case == pulse.OUTPUT else 1)
            self.assertEqual(modules.count("module-sine-source"), 2 if case == pulse.MIC else 0)
            if case == pulse.MIC:
                self.assertIn("flint_sine_a frequency=440", config)
                self.assertIn("flint_sine_b frequency=880", config)
            if case == pulse.OUTPUT:
                self.assertIn("set-default-sink flint_a", config)
                self.assertIn("sink_name=flint_b", config)

    def test_exact_filters_execute_only_owned_cases_and_append_to_llvm_profiles(self):
        for case in pulse.CASES:
            cmd = pulse.command(case, True)
            self.assertEqual(cmd[:4], ["cargo", "+1.98.0", "llvm-cov", "--no-report"])
            self.assertIn("--locked", cmd)
            self.assertIn("synthetic-media-tests", cmd)
            self.assertEqual(cmd[cmd.index("--") + 1:], ["--ignored", "--exact", "--format=pretty", case])
            if case in (pulse.FAILURE, pulse.FILTER):
                self.assertEqual(cmd[cmd.index("--test") + 1], "screen_audio_isolation")
            else:
                self.assertIn("--lib", cmd)
        with self.assertRaises(ValueError):
            pulse.command("unknown", False)

    def test_failure_case_requires_owned_stop_marker_and_real_test_pass(self):
        case = pulse.FAILURE
        success = f"test {case} ... ok\ntest result: ok. 1 passed; 0 failed"
        pulse.confirm(case, success, True)
        for log, stopped in [(success, False), ("test result: ok. 0 passed", True),
                             (success.replace(case, pulse.FILTER), True)]:
            with self.assertRaises(RuntimeError):
                pulse.confirm(case, log, stopped)

    def test_fixture_waits_for_all_three_live_streams(self):
        def stream(name, muted=False):
            return {"properties": {"application.name": name}, "mute": muted, "corked": False}

        playing = [stream("Flint"), stream("owned-game"), stream("Element")]
        self.assertTrue(pulse.tones_ready(playing))
        self.assertFalse(pulse.tones_ready(playing[:2]))
        self.assertFalse(pulse.tones_ready(playing[:2] + [stream("Element", True)]))
        self.assertFalse(pulse.tones_ready(playing + [stream("unrelated")]))

    def test_cleanup_reaps_only_launched_children_and_handles_timeout(self):
        child = Mock()
        child.poll.return_value = None
        child.wait.side_effect = [subprocess.TimeoutExpired("owned", 3), -9]
        pulse.stop(child)
        child.terminate.assert_called_once()
        child.kill.assert_called_once()
        self.assertEqual(child.wait.call_count, 2)
        exited = Mock()
        exited.poll.return_value = 0
        pulse.stop(exited)
        exited.terminate.assert_not_called()
        exited.kill.assert_not_called()

    def test_exit_101_reports_only_bounded_source_locations_and_error_codes(self):
        from contextlib import redirect_stdout

        diagnostic = "thread 'owned' panicked at src/microphone.rs:558:17:\n"
        output = "error[E0277]: private contents\n" + diagnostic * 100 + "untrusted output"
        result = subprocess.CompletedProcess(["cargo"], 101, output)
        captured = io.StringIO()
        with patch("run_local_pulse.subprocess.run", return_value=result), redirect_stdout(captured):
            with self.assertRaises(subprocess.CalledProcessError):
                pulse.exercise(Path("."), pulse.MIC, True, {}, Mock())
        message = captured.getvalue()
        self.assertIn("src/microphone.rs:558:17", message)
        self.assertIn("E0277", message)
        self.assertNotIn("private contents", message)
        self.assertNotIn("untrusted output", message)
        self.assertLess(len(message), 512)

    def test_only_the_failure_fixture_stops_its_own_daemon_on_request(self):
        for case in (pulse.FAILURE, pulse.FILTER):
            with tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                root.joinpath("stop-request").write_text("owned fixture only")
                daemon = Mock()
                daemon.poll.return_value = None
                with patch("run_local_pulse.subprocess.run") as run:
                    def invoke(cmd, **kwargs):
                        if case == pulse.FAILURE:
                            self.assertTrue(stopped.wait(timeout=1))
                        return subprocess.CompletedProcess(cmd, 0,
                            f"test {case} ... ok\ntest result: ok. 1 passed; 0 failed")


                    stopped = threading.Event()
                    daemon.terminate.side_effect = stopped.set
                    run.side_effect = invoke
                    with patch("builtins.print"):
                        pulse.exercise(root, case, True, {}, daemon)
                    self.assertEqual(stopped.is_set(), case == pulse.FAILURE)

    def test_filter_failure_stops_all_owned_processes_and_exits_temp_context(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            children = []

            def launch(cmd, **kwargs):
                env = kwargs["env"]
                self.assertEqual(env["PULSE_SERVER"], "unix:" + str(root / "pulse.sock"))
                if cmd[0] == "pulseaudio":
                    self.assertIn("-n", cmd)
                    self.assertIn("--daemonize=no", cmd)
                child = Mock()
                child.poll.return_value = None
                if cmd[0] == "ffmpeg":
                    self.assertIn("lavfi", cmd)

                    child.stdout = io.BytesIO()
                children.append(child)
                return child

            with patch("run_local_pulse.tempfile.TemporaryDirectory") as temp, \
                    patch("run_local_pulse.subprocess.Popen", side_effect=launch), \
                    patch("run_local_pulse.ready"), \
                    patch("run_local_pulse.exercise", side_effect=TimeoutError):
                temp.return_value.__enter__.return_value = directory
                with self.assertRaises(TimeoutError):
                    pulse.run(pulse.FILTER, True)
                temp.assert_called_once_with(prefix="flint-owned-audio-", dir="/tmp")
                temp.return_value.__exit__.assert_called_once()
            self.assertEqual(len(children), 7)
            for child in children:
                child.terminate.assert_called_once()
                child.wait.assert_called_once()

    @patch("run_local_pulse.subprocess.run")
    def test_startup_error_fails_before_asking_pactl_for_devices(self, invoke):
        daemon = Mock()
        daemon.poll.return_value = 1
        with self.assertRaises(RuntimeError):
            pulse.ready({}, daemon, "sinks", lambda _: True)
        invoke.assert_not_called()
