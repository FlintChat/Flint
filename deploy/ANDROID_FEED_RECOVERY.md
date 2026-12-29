# Restoring the Android feed for the installed root publisher

For the feed host administrator only. The receiver runs the copy of
`publish-android.py` installed under `/opt/flint-android`. Updating the Git
checkout alone does not update that copy. The failure on
[PR #405](https://github.com/FlintChat/Flint/actions/runs/52364726340) occurred at
`trusted(feed)`, before activation. This offline tool handles the specific
`flintprod` ownership reported in [#408](https://github.com/FlintChat/Flint/pull/408).

1. Confirm that the root publisher is the intended **exclusive** Android writer.
   If the private publisher still writes as `flintprod`, stop here and coordinate
   the handoff first. Pause both writers and prevent changes to the web tree.
2. On the host, use a reviewed, administrator-controlled copy of the tool.
   Inspect the path and save the current UID, GID, mode and active manifest digest.
   Confirm that the active release is trusted before changing ownership.

   ```sh
   feed=/var/www/html/orbitchat-native/android
   namei -l "$feed/releases"
   stat -c '%u:%g %a %n' "$feed" "$feed/releases"
   sha256sum "$feed/mobile-update-manifest.json"
   python3 -I deploy/repair_android_feed.py
   ```

3. If both directories match the expected layout and require migration, run
   the following once. This changes only the owner UID of the two named
   directories when owned by `flintprod`. It preserves groups, modes, release
   files, manifests and signing material. Unexpected paths or owners require
   investigation. Do not use recursive permission changes.

   ```sh
   sudo python3 -I deploy/repair_android_feed.py --apply
   sudo python3 -I /opt/flint-android/publish-android.py --mode Inspect
   sha256sum "$feed/mobile-update-manifest.json"
   ```

4. Verify the digest is unchanged. If the handoff must be reversed before
   publication, keep writers stopped and restore the recorded UIDs on the
   same directories after rechecking the paths. Verify ownership and digest.
5. Resume only the selected publisher. Check the live version and current
   approved main SHA before retrying the signed Android release. If a newer
   build already shipped, verify it first. Verify both public manifests and
   the APK using the production signing pin. Retain the previous release.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {"platform":"Linux","kind":"automated","area":"infrastructure","command":"unshare --user --map-auto --map-root-user --mount bash -ec 'umask 022; mount -t tmpfs -o size=2m tmpfs /var; mkdir /var/tmp; export TMPDIR=/var/tmp; FLINT_FEED_FIXTURE=1 python3 -B -m unittest discover -s deploy -p test_repair_android_feed.py; FLINT_PUBLISH_FIXTURE=1 python3 -B -m unittest discover -s screenshare/android/scripts -p test_publish_android.py'","environment":"Isolated Linux user and mount namespaces, private tmpfs, synthetic fixtures","result":"PASS","source":"self-reported","artifact":"deploy/test_repair_android_feed.py (6 tests) and screenshare/android/scripts/test_publish_android.py (7 tests), no skips"},
    {"platform":"Windows","kind":"automated","area":"infrastructure","command":"Offline feed ownership recovery","environment":"Windows","result":"NOT RUN","source":"self-reported","artifact":"None","reason":"The receiver and ownership handoff are Linux-only"}
  ],
  "limitations": ["No production filesystem access. The administrator must confirm the exclusive writer and perform recovery on the host. No signed release was rerun."]
}
```
