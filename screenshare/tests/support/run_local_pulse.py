"""Run four existing Linux audio tests against per-case, device-free PulseAudio servers."""

import argparse
from contextlib import ExitStack
import json
import os
import re
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parents[3]
FILTER = "private_call_tones_are_absent_from_application_capture"
FAILURE = "persistent_enumeration_failure_closes_the_audio_stream"
MIC = "microphone::tests::default_microphone_follows_owned_pulse_sources"
OUTPUT = "audio_playback::tests::switch_live_call_between_owned_outputs"
CASES = (FILTER, FAILURE, MIC, OUTPUT)
TONES = {"owned-game": 1000, "Flint": 440, "Element": 880}


def environment(root):
    # No inherited session bus, sound server, socket, device override or display.
    keep = ("PATH", "USER", "LANG", "CARGO_TARGET_DIR", "CARGO_BUILD_JOBS", "CARGO_PROFILE_DEV_DEBUG",
            "CARGO_PROFILE_TEST_DEBUG", "RUSTFLAGS", "CC", "CXX", "LD_LIBRARY_PATH", "PKG_CONFIG_PATH")
    client = root / "client.conf"
    address = "unix:" + str(root / "pulse.sock")
    client.write_text(f"autospawn = no\ndefault-server = {address}\n")
    return {
        **{key: os.environ[key] for key in keep if key in os.environ},
        "CARGO_HOME": os.environ.get("CARGO_HOME") or str(Path.home() / ".cargo"),
        "RUSTUP_HOME": os.environ.get("RUSTUP_HOME") or str(Path.home() / ".rustup"),
        "DISABLE_TELEMETRY": "1", "HOME": str(root), "XDG_RUNTIME_DIR": str(root),
        "PULSE_SERVER": address, "PULSE_CLIENTCONFIG": str(client),
        "SDL_AUDIODRIVER": "dummy", "SDL_VIDEODRIVER": "dummy", "QT_QPA_PLATFORM": "offscreen",
    }


def configuration(root, case):
    # pulseaudio -n skips default.pa. Only these modules can create endpoints.
    lines = [f"load-module module-native-protocol-unix socket={root / 'pulse.sock'} auth-anonymous=1",
             "load-module module-null-sink sink_name=flint_a rate=48000 channels=2"]
    if case == OUTPUT:
        lines.append("load-module module-null-sink sink_name=flint_b rate=48000 channels=2")
    if case == MIC:
        lines.extend(["load-module module-sine-source source_name=flint_sine_a frequency=440 rate=48000",
                      "load-module module-sine-source source_name=flint_sine_b frequency=880 rate=48000"])
    return "\n".join([*lines, "set-default-sink flint_a", ""])


def command(case, coverage):
    if case not in CASES:
        raise ValueError("Only isolated audio tests can run")
    target = ["--test", "screen_audio_isolation"] if case in (FILTER, FAILURE) else ["--lib"]
    action = ["llvm-cov", "--no-report"] if coverage else ["test"]
    return ["cargo", "+1.98.0", *action, "--locked", "--manifest-path", "screenshare/Cargo.toml",
            "-p", "screenshare", "--features", "synthetic-media-tests", *target, "--",
            "--ignored", "--exact", "--format=pretty", case]


def confirm(case, output, stopped):
    if f"test {case} ..." not in output or "test result: ok. 1 passed; 0 failed" not in output:
        raise RuntimeError(f"No passing result for {case}")
    if case == FAILURE and not stopped:
        raise RuntimeError("The test did not request shutdown of its PulseAudio fixture")


def tones_ready(streams):
    return (len(streams) == len(TONES)
            and {s["properties"].get("application.name") for s in streams} == set(TONES)
            and all(not s["mute"] and not s["corked"] for s in streams))


def stop(child):
    if child.poll() is None:
        child.terminate()
        try:
            child.wait(timeout=3)
        except subprocess.TimeoutExpired:
            child.kill()
            child.wait(timeout=3)


def exercise(root, case, coverage, env, daemon):
    done = threading.Event()
    stopped = threading.Event()

    def watch():
        while not done.wait(0.02):
            if (root / "stop-request").exists() and daemon.poll() is None:
                daemon.terminate()
                stopped.set()
                return

    watcher = threading.Thread(target=watch, daemon=True) if case == FAILURE else None
    if watcher:
        watcher.start()
    try:
        # GNU timeout applies to the whole test process group, including child utilities.
        result = subprocess.run(["timeout", "-k", "5s", "480s", *command(case, coverage)], cwd=ROOT, env=env,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=500)
        if result.returncode:
            # Keep actionable locations, never arbitrary test or subprocess output.
            fields = re.findall(
                r"(?:src/(?:microphone|audio_playback)|tests/screen_audio_isolation)\.rs:[0-9]{1,6}:[0-9]{1,6}"
                r"|error\[E[0-9]{4}\]", result.stdout,
            )
            detail = ", ".join(list(dict.fromkeys(fields))[:5]) or "no Rust diagnostic location"
            print(f"{case} failed (exit {result.returncode}): {detail}", flush=True)
        result.check_returncode()
    finally:
        done.set()
        if watcher:
            watcher.join(timeout=1)
    confirm(case, result.stdout, stopped.is_set())
    print(f"test {case} ... ok", flush=True)


def ready(env, daemon, kind, expected):
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        if daemon.poll() is not None:
            raise RuntimeError("Owned PulseAudio server exited during startup")
        result = subprocess.run(["pactl", "-f", "json", "list", kind], env=env,
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=2)
        if result.returncode == 0 and expected(json.loads(result.stdout)):
            return
        time.sleep(0.1)
    raise TimeoutError(f"Private PulseAudio {kind} were not ready")


def run(case, coverage):
    with tempfile.TemporaryDirectory(prefix="flint-owned-audio-", dir="/tmp") as directory, ExitStack() as children:
        root = Path(directory)
        env = environment(root)
        config = root / "pulse.pa"
        config.write_text(configuration(root, case))

        def spawn(*args, **kwargs):
            child = subprocess.Popen(args, env=env, **kwargs)
            children.callback(stop, child)
            return child

        daemon = spawn("pulseaudio", "-n", "--daemonize=no", "--use-pid-file=no",
                       "--exit-idle-time=-1", "--disable-shm", "--file=" + str(config))
        sinks = {"flint_a", "flint_b"} if case == OUTPUT else {"flint_a"}
        ready(env, daemon, "sinks", lambda rows: {row["name"] for row in rows} == sinks)
        if case == MIC:
            ready(env, daemon, "sources", lambda rows: {row["name"] for row in rows} ==
                  {"flint_sine_a", "flint_sine_b", "flint_a.monitor"})
        if case in (FILTER, FAILURE):
            # Same real FFmpeg -> pacat path as desktop-media-fixtures.py.
            for name, hz in TONES.items():
                source = spawn("ffmpeg", "-nostdin", "-v", "error", "-re", "-f", "lavfi", "-i",
                               f"sine=frequency={hz}:sample_rate=48000", "-ac", "2", "-f", "s16le", "pipe:1",
                               stdout=subprocess.PIPE)
                with source.stdout:
                    spawn("pacat", "--playback", "--raw", "--format=s16le", "--rate=48000", "--channels=2",
                          "--latency-msec=20", "--client-name=" + name, "--property=application.name=" + name,
                          "--property=application.process.binary=" + name, stdin=source.stdout)
            ready(env, daemon, "sink-inputs", tones_ready)
        exercise(root, case, coverage, env, daemon)
        if case == FILTER:
            # Failing private generators must not masquerade as successful filtering.
            ready(env, daemon, "sink-inputs", tones_ready)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--coverage", action="store_true", help="Append profiles before the stable llvm-cov report")
    args = parser.parse_args()
    if sys.platform != "linux" or os.getuid() == 0:
        parser.error("Use a disposable non-root Linux runner")
    for test in CASES:
        run(test, args.coverage)
