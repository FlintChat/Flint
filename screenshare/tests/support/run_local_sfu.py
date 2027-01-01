"""Run Flint's four device-free Rust media tests against one disposable Linux SFU."""

import argparse
import base64
from contextlib import contextmanager
import hashlib
import hmac
import http.client
import json
import os
from pathlib import Path
import secrets
import select
import socket
import socketserver
import subprocess
import sys
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parents[3]
# Same immutable server as .github/workflows/backend.yml.
IMAGE = "livekit/livekit-server@sha256:b0d5e14b41154c43a4b0128f58f82be2aa2ed1eaddbc4bb9aec2913b4fc23df2"
VIDEO_CASE = "synthetic_video_is_encoded_and_decoded_with_requested_codec"
SESSION_CASE = "synthetic_video_replacement_survives_stale_stop_and_releases_receiver"
CASES = (
    "rtc::remote_video_ownership_tests::live_audio_settings_keep_the_same_room_and_mute",
    "rtc::remote_video_ownership_tests::unsubscribing_previous_track_keeps_replacement_video",
    VIDEO_CASE,
    SESSION_CASE,
)


def grants(secret, room, now):
    def encode(data):
        return base64.urlsafe_b64encode(data).rstrip(b"=").decode()

    def token(identity):
        claims = {"iss": "flint-ci", "sub": identity, "nbf": now - 10, "exp": now + 600,
                  "video": {"roomJoin": True, "room": room, "canPublish": True, "canSubscribe": True}}
        header = encode(json.dumps({"alg": "HS256", "typ": "JWT"}).encode())
        body = header + "." + encode(json.dumps(claims).encode())
        return body + "." + encode(hmac.new(secret.encode(), body.encode(), hashlib.sha256).digest())

    return {role: token(role) for role in ("sender", "receiver")}


def command(coverage, case):
    targets = {VIDEO_CASE: "native-video", SESSION_CASE: "synthetic_session"}
    target = ["--test", targets[case]] if case in targets else ["--lib"]
    action = ["llvm-cov", "--no-report"] if coverage else ["test"]
    return ["cargo", "+1.98.0", *action, "--locked", "--manifest-path", "screenshare/Cargo.toml",
            "-p", "screenshare", "--features", "synthetic-media-tests", *target, "--",
            "--ignored", "--exact", "--test-threads=1", "--format=pretty", case]


def confirm(output, case):
    # Native WebRTC can write between libtest's case name and its result.
    if f"test {case} ..." not in output or "test result: ok. 1 passed; 0 failed" not in output:
        raise RuntimeError(f"No passing result for {case}")


def docker(*args, env=None):
    subprocess.run(["docker", *args], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, timeout=90, env=env)


def wait_ready(address):
    deadline = time.monotonic() + 30
    while time.monotonic() < deadline:
        connection = http.client.HTTPConnection(address, 7880, timeout=1)
        try:
            connection.request("GET", "/")
            if connection.getresponse().status == 200:
                return
        except (OSError, http.client.HTTPException):
            pass
        finally:
            connection.close()
        time.sleep(0.25)
    raise TimeoutError("Isolated LiveKit did not become ready")


def create_network(name):
    # A static SFU node IP requires an explicit subnet on Docker Engine.
    for attempt in range(3):
        prefix = f"10.{secrets.randbelow(256)}.{secrets.randbelow(256)}"
        try:
            docker("network", "create", "--internal", "--subnet", prefix + ".0/29", name)
            return prefix + ".2"
        except subprocess.CalledProcessError as error:
            if attempt == 2 or b"pool overlaps" not in (error.stderr or b"").lower():
                raise


@contextmanager
def server(config, secret):
    # WebRTC ignores loopback ICE candidates. Give the SFU a private bridge IP
    # reachable from this disposable Linux runner without publishing host ports.
    name = "flint-sfu-" + secrets.token_hex(12)
    address = create_network(name)
    try:
        docker("create", "--name", name, "--network", name, "--ip", address,
               "--user", f"{os.getuid()}:{os.getgid()}",
               "--security-opt", "no-new-privileges:true", "--cap-drop", "ALL",
               "--mount", f"type=bind,source={config},target=/fixture.yaml,readonly",
               "--env", "LIVEKIT_KEYS", IMAGE, "--config", "/fixture.yaml", "--node-ip", address,
               env={**os.environ, "LIVEKIT_KEYS": f"flint-ci: {secret}"})
        try:
            docker("start", name)
            wait_ready(address)
            yield address
        finally:
            docker("rm", "-f", name)
    finally:
        docker("network", "rm", name)


class SignalRelay(socketserver.BaseRequestHandler):
    """Expose just this SFU's signaling on a random loopback port for connect_synthetic."""

    def handle(self):
        try:
            with socket.create_connection((self.server.media_ip, 7880), timeout=5) as upstream:
                self.request.settimeout(5)
                sockets = (self.request, upstream)
                while True:
                    readable, _, _ = select.select(sockets, [], [], 60)
                    if not readable:
                        return
                    for source in readable:
                        data = source.recv(65536)
                        if not data:
                            return
                        (upstream if source is self.request else self.request).sendall(data)
        except OSError:
            # WebSocket peers may reset a socket while shutting down their rooms.
            return


def environment(port, tokens):
    keep = ("PATH", "HOME", "USER", "LANG", "CARGO_HOME", "CARGO_TARGET_DIR", "RUSTUP_HOME",
            "CARGO_BUILD_JOBS", "CARGO_PROFILE_DEV_DEBUG", "CARGO_PROFILE_TEST_DEBUG",
            "RUSTFLAGS", "CC", "CXX", "LD_LIBRARY_PATH", "PKG_CONFIG_PATH", "QT_QPA_PLATFORM")
    return {**{k: os.environ[k] for k in keep if k in os.environ},
            "DISABLE_TELEMETRY": "1", "SDL_AUDIODRIVER": "dummy", "SDL_VIDEODRIVER": "dummy",
            "ORBITCHAT_TEST_CODEC": "h264", "ORBITCHAT_TEST_FPS": "30",
            "SCREENSHARE_TEST_DISPOSABLE": "1", "ORBITCHAT_TEST_MEDIA_TOKENS": str(tokens),
            "ORBITCHAT_TEST_LIVEKIT_URL": f"ws://127.0.0.1:{port}"}


def run(coverage):
    if not coverage:
        # A cold build may take longer than the lifetime of the disposable grants.
        for case in (CASES[0], VIDEO_CASE, SESSION_CASE):
            cmd = command(False, case)
            subprocess.run(cmd[:cmd.index("--")] + ["--no-run"], cwd=ROOT, timeout=3600, check=True)
    with tempfile.TemporaryDirectory(prefix="flint-sfu-") as directory:
        config = Path(directory) / "fixture.yaml"
        tokens = Path(directory) / "grants.json"
        secret = secrets.token_urlsafe(32)
        # Explicit local STUN avoids the default public STUN list in client ICE grants.
        config.write_text("port: 7880\nrtc:\n  tcp_port: 7881\n  udp_port: 7882\n"
                          "  use_external_ip: false\n  stun_servers: ['127.0.0.1:3478']\n")
        config.chmod(0o600)
        with server(config, secret) as address, socketserver.ThreadingTCPServer(("127.0.0.1", 0), SignalRelay) as relay:
            relay.media_ip = address
            relay.daemon_threads = True
            thread = threading.Thread(target=relay.serve_forever, daemon=True)
            thread.start()
            try:
                # The audio test cancels asynchronously. Do not reuse the room or
                # participant sessions while the SFU may still be retiring them.
                for case in CASES:
                    cmd = command(coverage, case)
                    credentials = grants(secret, secrets.token_hex(16), int(time.time()))
                    tokens.write_text(json.dumps(credentials))
                    tokens.chmod(0o600)
                    env = environment(relay.server_address[1], tokens)
                    result = subprocess.run(cmd, cwd=ROOT, env=env, stdout=subprocess.PIPE,
                                            stderr=subprocess.STDOUT, text=True, timeout=480)
                    # Never echo native logs, even on failure. They may include
                    # signaling credentials in encoded or truncated form.
                    if result.returncode:
                        panics = result.stdout.count("panicked at ")
                        print(f"{case} failed (exit {result.returncode}, panics {panics})", flush=True)
                    result.check_returncode()
                    confirm(result.stdout, case)
                    print(f"test {case} ... ok", flush=True)
            finally:
                relay.shutdown()
                thread.join(timeout=3)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--coverage", action="store_true", help="Append to this job's stable llvm-cov profiles")
    if sys.platform != "linux" or os.getuid() == 0:
        parser.error("Requires a non-root disposable Linux runner with a local Docker bridge")
    run(parser.parse_args().coverage)
