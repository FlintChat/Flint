#!/usr/bin/env bash
set -euo pipefail
repo_root=/home/scr/flint
sha=
while (($#)); do case "$1" in --sha) sha=${2-}; shift 2;; *) echo "Unknown option: $1" >&2; exit 2;; esac; done
[[ "$sha" =~ ^[0-9a-f]{40}$ ]] || { echo "A full commit SHA is required" >&2; exit 2; }
worktree="/home/scr/flint-android-release-$sha"
output="$worktree/bundle"
state=/home/scr/flint-release-state
mkdir -p "$state"
exec 9>"$state/android.lock"
flock -n 9 || { echo "another Android release is running" >&2; exit 75; }
[[ ! -e "$worktree" ]] || { echo "release worktree already exists" >&2; exit 1; }
git -C "$repo_root" fetch --prune --no-tags origin main "$sha" 2>/dev/null || true
git -C "$repo_root" cat-file -e "$sha^{commit}" 2>/dev/null || git -C "$repo_root" fetch --no-tags origin "$sha"
git -C "$repo_root" worktree add --detach "$worktree" "$sha"
trap 'git -C "$repo_root" worktree remove --force "$worktree" >/dev/null 2>&1 || true' EXIT
live_version=$(curl --fail --silent --show-error https://ghostdrive.zapto.org/native/android/mobile-update-manifest.json | python3 -c 'import json,sys; print(json.load(sys.stdin)["version"])')
live_code=$(curl --fail --silent --show-error https://ghostdrive.zapto.org/native/android/mobile-update-manifest.json | python3 -c 'import json,sys; print(json.load(sys.stdin)["version_code"])')
read -r version code < <(python3 - "$worktree/screenshare/android/kotlin/app/build.gradle.kts" "$worktree/screenshare/android/kotlin/gradle.properties" "$live_version" "$live_code" <<'PY'
import re, sys
from pathlib import Path
gradle_path, properties_path, live, live_code = sys.argv[1:]
gradle = Path(gradle_path).read_text()
properties = Path(properties_path).read_text()
version_match = re.search(r'^flintVersionName=(\d+\.\d+\.\d+)$', properties, re.M)
code_match = re.search(r'^flintVersionCode=(\d+)$', properties, re.M)
if version_match and code_match:
    source, source_code = version_match.group(1), int(code_match.group(1))
else:
    source = re.search(r'^\s*versionName\s*=\s*"(\d+\.\d+\.\d+)"\s*$', gradle, re.M).group(1)
    source_code = int(re.search(r'^\s*versionCode\s*=\s*(\d+)\s*$', gradle, re.M).group(1))
def v(s): return tuple(map(int, s.split('.')))
base = max(v(source), v(live))
print(f"{base[0]}.{base[1]}.{base[2] + 1}", max(source_code, int(live_code)) + 1)
PY
)
python3 - "$worktree/screenshare/android/kotlin/app/build.gradle.kts" "$worktree/screenshare/android/kotlin/gradle.properties" "$version" "$code" <<'PY'
import pathlib, re, sys
gradle_path, properties_path, version, code = sys.argv[1:]
properties = pathlib.Path(properties_path)
raw = properties.read_text()
if re.search(r'^flintVersionName=', raw, re.M) and re.search(r'^flintVersionCode=', raw, re.M):
    raw = re.sub(r'^flintVersionName=.*$', f'flintVersionName={version}', raw, flags=re.M)
    raw = re.sub(r'^flintVersionCode=.*$', f'flintVersionCode={code}', raw, flags=re.M)
    properties.write_text(raw)
else:
    gradle = pathlib.Path(gradle_path)
    raw = gradle.read_text()
    raw = re.sub(r'^(\s*versionName\s*=\s*")[^"]+("\s*)$', rf'\g<1>{version}\g<2>', raw, flags=re.M)
    raw = re.sub(r'^(\s*versionCode\s*=\s*)\d+(\s*)$', rf'\g<1>{code}\g<2>', raw, flags=re.M)
    gradle.write_text(raw)
PY
mkdir -p "$output"
docker run --rm --user 0:0 -v "$worktree:/source" -v flint-android-sdk-cache:/opt/android-sdk-linux -v /home/scr/.cache/flint-android-gradle:/root/.gradle -v /home/scr/.config/flint-release/android:/run/secrets:ro ghcr.io/cirruslabs/android-sdk:35 bash -lc '
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq openjdk-17-jdk curl unzip
yes | sdkmanager --licenses >/dev/null || true
sdkmanager "platforms;android-35" "build-tools;35.0.0" >/dev/null
cd /source
export JAVA_HOME=/usr/lib/jvm/java-17-openjdk-amd64
chmod +x gradlew
./gradlew -p screenshare/android/kotlin --no-daemon --max-workers=2 :app:assembleRelease
unsigned=/source/screenshare/android/kotlin/app/build/outputs/apk/release/app-arm64-v8a-release-unsigned.apk
zipalign=/opt/android-sdk-linux/build-tools/35.0.0/zipalign
apksigner=/opt/android-sdk-linux/build-tools/35.0.0/apksigner
aligned=/tmp/flint-arm64-aligned.apk
signed=/source/bundle/Flint-'"$version"'-arm64.apk
"$zipalign" -P 16 4 "$unsigned" "$aligned"
export FLINT_RELEASE_PASSWORD=$(tr -d "\r\n" < /run/secrets/password)
"$apksigner" sign --ks /run/secrets/flint-release.jks --ks-pass env:FLINT_RELEASE_PASSWORD --key-pass env:FLINT_RELEASE_PASSWORD --out "$signed" "$aligned"
"$apksigner" verify --verbose --print-certs "$signed" >/dev/null
chown -R 1000:1000 /source/bundle /source/screenshare/android/kotlin
'
python3 - "$output" "$version" "$code" <<'PY'
import hashlib, json, pathlib, sys
bundle, version, code = map(str, sys.argv[1:])
bundle = pathlib.Path(bundle); apk = bundle / f"Flint-{version}-arm64.apk"; raw = apk.read_bytes()
manifest={"schema":1,"version":version,"version_code":int(code),"url":f"https://ghostdrive.zapto.org/native/android/releases/{version}/Flint-{version}-arm64.apk","bytes":len(raw),"sha256":hashlib.sha256(raw).hexdigest(),"package":"dev.flint","abi":"arm64-v8a","min_sdk":28,"apk_signer_sha256":"5ab606000aa886bd4f580c0fd7f6eff53ca456d60bd77fabbbc704d542c2646e"}
(bundle/"mobile-update-manifest.json").write_text(json.dumps(manifest,separators=(",",":"))+"\n")
print(json.dumps({"version":version,"version_code":int(code),"bytes":len(raw),"sha256":manifest["sha256"]}))
PY
chown -R 1000:1000 "$worktree"
