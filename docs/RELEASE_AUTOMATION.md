# Flint update automation

The public release workflow validates eligibility on GitHub-hosted Ubuntu. Only
the private release repository runs packaging, signing and delivery. Keep both
production switches off during staging. The Rust CodeQL schedule is independent.

## Staging

In the private repository, run the release workflow with mode `staging` and
the full SHA of the current public main. The release tooling is checked out
separately. Application sources must match the public main tip and a merged
same-repository PR from socir9 or Blendehr with successful applicable PR checks.
The private staging branch is restricted in the workflow to a manual owner run.
Open public PR heads and stale commits are rejected.

The staging plan requests both channels. It reads the server ledger before
building. Windows and Arch ship together under one signed manifest. Their
version is the next patch above the highest of Cargo, the current production
feed and the selected channel's high-water mark. The plan passes that same
version to each desktop job. Android has a separate version and monotonically
increasing versionCode. The build modifies only disposable source copies.

The staging URLs are under `/native/staging/flint/` and
`/native/staging/android/`. These are HTTPS endpoints accessible to anyone
who knows the URLs. Never put signing keys, runner data or logs in a feed.
Production remains under `/native/flint/` and `/native/android/`.

## Recovery and reruns

The receiver locks the selected platform and persists its state outside the
web root in `/var/lib/flint-publisher/<channel>/{desktop,android}.json`.
A receipt records the public commit SHA, version, Android code if applicable,
and exact manifest digest. Each channel has independent state. A write-ahead
record precedes the immutable directory rename and atomic manifest replacement.
The receiver finishes an interrupted activation under lock on the next request.
Unexpected state, stale manifest digest, duplicate SHA with different bytes,
version conflicts, invalid signatures and mismatched payloads stop publication.

A full rerun always starts with the gate and plan. An already published SHA
skips compilation, signing and activation for that platform. A manual rerun
verifies the existing immutable files over HTTPS again. After partial success
only the missing platform is built. Use a fresh dispatch or **Re-run all jobs**
to recompute the plan. Artifact names include the attempt number. Do not mix
downloads from separate attempts or delete state to retry a deployment.

A receipt describes activation on disk. A successful delivery also requires
HTTPS verification of the stable and versioned manifests and all payloads.
On readback failure inspect the endpoints before any rollback. Previous stable
metadata is retained by digest outside the web root and earlier releases stay
immutable. Restoring a pointer does not remove a receipt or allow version reuse.

See [runner setup](../.github/RELEASE-RUNNERS.md).

## Server-side source and backend build

`.github/workflows/server-auto-update.yml` sends the checked-in remote updater
to the pinned `technolutions` SSH destination. The server fetches the exact
commit into `/home/scr/flint`, refuses to overwrite a dirty checkout, and builds an
immutable `orbitchat-api:<sha>` image from the server's Docker cache, then
activates the API through the running Compose project. Activation keeps the
previous Compose file and rolls back automatically when the container does not
become healthy. The workflow never stores or transmits a password and never runs as root. Configure
`FLINT_SERVER_HOST`, `FLINT_SERVER_USER`, `FLINT_SERVER_SSH_KEY`, and
`FLINT_SERVER_KNOWN_HOSTS` as repository variables and secrets. This workflow
updates the backend API. Signed desktop and Android feed publication remains a
separate release process.

## Server Android signed release

The private pipeline is the production writer. After an Android push to main,
`server-android-release.yml` checks the public feed without signing credentials.
It waits up to one hour for an APK containing the expected client fingerprint.
The fingerprint covers the paths and bytes of `app/src/main` and the app Gradle
build script. It identifies client inputs, not a Git commit or a signing identity.
The verifier independently checks the pinned signing certificate, package,
version, ABI, SDK, both manifests and APK bytes. A missing fingerprint or stale
build cannot pass. A timeout requires checking the private release run and its
production ledger. Re-run the readback after the private publisher completes.

### Legacy operator workflow

Use the manual `legacy_publish` input on main only if the release owner has
confirmed that the private writer is inactive and the original root-owned
feed layout has been restored. Do not change directory ownership to force
the legacy publisher through a trust check. The installed receiver requires
canonical root-owned directories without group or world write access. An
`Untrusted feed directory` exception at `trusted(feed)` occurs before activation.

The manual job builds the Kotlin ARM64 release inside the pinned
`ghcr.io/cirruslabs/android-sdk:35` image on technolutions, selects a version
above the live Android feed, signs with the server-only keystore, verifies the
certificate digest, and sends the exact bundle through the forced
`flint-android` receiver. The receiver keeps immutable release directories and
rollback metadata. It requires `FLINT_ANDROID_PUBLISH_SSH_KEY` and
`FLINT_PUBLISH_KNOWN_HOSTS` in GitHub Actions.

## Desktop signing gate

Linux package compilation is available on technolutions through the pinned Arch
builder. Windows desktop publication still requires a Windows Authenticode
verification environment or an approved Windows signing runner. The Linux host
has no Windows OS verification API, so the release authority intentionally stops
before creating a desktop manifest when that gate is absent. No desktop package
is reported as signed until this gate passes.
