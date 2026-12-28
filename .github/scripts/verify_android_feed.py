"""Verify what Android clients receive from the private release publisher."""
import hashlib
import os
from pathlib import Path
import re
import runpy
import subprocess
import tempfile
import time
import urllib.request

ROOT = Path(__file__).resolve().parents[2]
TRANSFER = runpy.run_path(str(ROOT / "screenshare/android/scripts/transfer-update.py"))
POLICY = TRANSFER["policy"]
PUBLISHER = TRANSFER["publisher"]
FEED = POLICY["origin"] + "android/"
MANIFEST = TRANSFER["MANIFEST"]


def client_hash(app):
    # Same relative paths and file digests as the release resValue in build.gradle.kts.
    files = [app / "build.gradle.kts"]
    files.extend(p for p in (app / "src/main").rglob("*") if p.is_file())
    digest = hashlib.sha256()
    for path in sorted(files, key=lambda p: p.relative_to(app).as_posix()):
        digest.update(path.relative_to(app).as_posix().encode() + b"\0")
        digest.update(hashlib.sha256(path.read_bytes()).digest())
    return digest.hexdigest()


def apk_hash(apk, meta, tools):
    def run(tool, *args):
        return subprocess.check_output([tools / tool, *args], text=True, timeout=90)

    certs = run("apksigner", "verify", "--print-certs", apk)
    pins = re.findall(r"^Signer #\d+ certificate SHA-256 digest: (\w+)$", certs, re.M)
    if pins != [POLICY["signerSha256"]]:
        raise ValueError("Unexpected signing certificate")
    info = run("aapt", "dump", "badging", apk)
    package = f"package: name='{POLICY['package']}' versionCode='{meta['version_code']}' versionName='{meta['version']}'"
    if (not info.startswith(package) or f"native-code: '{POLICY['abi']}'" not in info.splitlines()
            or f"sdkVersion:'{POLICY['minSdk']}'" not in info.splitlines()):
        raise ValueError("APK identity differs from the release manifest")
    return embedded_hash(apk, tools)


def embedded_hash(apk, tools):
    table = subprocess.check_output([tools / "aapt2", "dump", "resources", apk], text=True, timeout=90)
    match = re.search(r'string/flint_client_sha256\s+\(\) "([a-f0-9]{64})"', table)
    return match.group(1) if match else None


def verify(wait_seconds=0):
    tools = Path(os.environ["ANDROID_HOME"]) / "build-tools" / POLICY["buildToolsVersion"]
    expected = client_hash(ROOT / "screenshare/android/kotlin/app")
    opener = urllib.request.build_opener(TRANSFER["NoRedirect"]())

    def fetch(url, limit):
        with opener.open(url, timeout=90) as response:
            data = response.read(limit + 1)
        if len(data) > limit:
            raise ValueError("Response exceeds expected size")
        return data

    deadline = time.monotonic() + wait_seconds
    last = None
    while True:
        raw = fetch(FEED + MANIFEST, 16384)
        if raw != last:
            meta = PUBLISHER["load"](raw)
            name = PUBLISHER["validate"](meta, POLICY)
            if fetch(FEED + "releases/" + meta["version"] + "/" + MANIFEST, 16384) != raw:
                raise ValueError("Versioned manifest differs from public manifest")
            data = fetch(meta["url"], meta["bytes"])
            if len(data) != meta["bytes"] or hashlib.sha256(data).hexdigest() != meta["sha256"]:
                raise ValueError("Published APK differs from manifest")
            with tempfile.TemporaryDirectory() as tmp:
                apk = Path(tmp) / name
                apk.write_bytes(data)
                actual = apk_hash(apk, meta, tools)
            if actual == expected and fetch(FEED + MANIFEST, 16384) == raw:
                print("Verified public Android update", meta["version"], expected)
                return
            last = raw
            print("Waiting for private publisher. Current version:", meta["version"], flush=True)
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise TimeoutError("The live signed APK does not contain the expected Android client")
        time.sleep(min(60, remaining))


if __name__ == "__main__":
    verify(wait_seconds=3600)
