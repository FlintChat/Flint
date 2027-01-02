from contextlib import ExitStack, redirect_stdout
import io
import importlib.util
import ctypes
import hashlib
import json
import os
from pathlib import Path
import stat
import sys
import tempfile
import unittest
from types import SimpleNamespace
from unittest import mock

SPEC = importlib.util.spec_from_file_location("publisher", Path(__file__).with_name("publish-android.py"))
publisher = importlib.util.module_from_spec(SPEC)
if sys.platform == "win32":
    # The Linux publisher imports pwd at module scope. No host account lookup is allowed here.
    with mock.patch.dict(sys.modules, {"pwd": SimpleNamespace()}):
        SPEC.loader.exec_module(publisher)
else:
    SPEC.loader.exec_module(publisher)
POLICY = json.loads(Path(__file__).with_name("release-policy.json").read_text())


class PublicationTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="flint-publish-test-")
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name).resolve()
        self.feed = self.root / "feed"
        self.bundle = self.root / "bundle"
        old = self.release(self.feed / "releases" / "0.2.23", "0.2.23", 20223)
        (self.feed / publisher.MANIFEST).write_bytes(old)
        self.release(self.bundle, "0.2.24", 20224)

    def release(self, directory, version, code, payload=b"signed-apk-fixture"):
        directory.mkdir(parents=True)
        apk = f"Flint-{version}-arm64.apk"
        (directory / apk).write_bytes(payload)
        raw = json.dumps(dict(schema=1, version=version, version_code=code,
            url=POLICY["origin"] + f"android/releases/{version}/{apk}",
            bytes=len(payload), sha256=hashlib.sha256(payload).hexdigest(),
            package=POLICY["package"], abi=POLICY["abi"], min_sdk=POLICY["minSdk"],
            apk_signer_sha256=POLICY["signerSha256"])).encode()
        (directory / publisher.MANIFEST).write_bytes(raw)
        return raw

    def snapshot(self):
        return {p.relative_to(self.root): p.read_bytes() for p in self.root.rglob("*") if p.is_file()}

    def test_dry_plan_retains_rollback(self):
        before = self.snapshot()
        state = publisher.plan(self.feed, self.bundle, POLICY)
        self.assertEqual(state["old"]["version"], "0.2.23")
        self.assertFalse(state["same"])
        self.assertEqual(before, self.snapshot())

    def test_immutable_collision(self):
        self.release(self.feed / "releases" / "0.2.24", "0.2.24", 20224, b"different-apk")
        with self.assertRaises(ValueError):
            publisher.plan(self.feed, self.bundle, POLICY)

    def test_identical_retry(self):
        self.assertTrue(publisher.plan(self.feed, self.feed / "releases" / "0.2.23", POLICY)["same"])

    def test_downgrade_and_reused_code(self):
        for version, code in [("0.2.22", 20222), ("0.2.25", 20223)]:
            bundle = self.root / version
            self.release(bundle, version, code)
            with self.assertRaises(ValueError):
                publisher.plan(self.feed, bundle, POLICY)

    def test_corruption_and_signer(self):
        (self.bundle / "Flint-0.2.24-arm64.apk").write_bytes(b"corrupt")
        with self.assertRaises(ValueError):
            publisher.plan(self.feed, self.bundle, POLICY)
        state = json.loads((self.bundle / publisher.MANIFEST).read_bytes())
        state["apk_signer_sha256"] = "0" * 64
        with self.assertRaises(ValueError):
            publisher.validate(state, POLICY)

    def test_duplicate_json_fields(self):
        with self.assertRaises(ValueError):
            publisher.load(b'{"schema":1,"schema":2}')

    def test_manifest_type_bounds_and_origin_are_checked_independently(self):
        valid = publisher.load((self.bundle / publisher.MANIFEST).read_bytes())
        for field, rejected in [
            ("version", ("01.2.3", "1.2.3-beta", None)),
            ("version_code", (True, 0, 2100000001)),
            ("bytes", (True, -1, 0, 128 * 1024 * 1024 + 1)),
            ("sha256", ("Z" * 64, "a" * 63)),
            ("url", (valid["url"] + "?archive=old", "https://example.invalid/update.apk")),
        ]:
            for value in rejected:
                with self.subTest(field=field, value=value), self.assertRaises(ValueError):
                    publisher.validate({**valid, field: value}, POLICY)
        for size in (1, 128 * 1024 * 1024):
            candidate = {**valid, "bytes": size, "version_code": 2100000000}
            self.assertEqual(publisher.validate(candidate, POLICY), "Flint-0.2.24-arm64.apk")

    def test_extra_bundle_content_or_linked_apk_prevents_planning(self):
        extra = self.bundle / "additional"
        extra.write_bytes(b"unexpected")
        with self.assertRaisesRegex(ValueError, "contents differ"):
            publisher.plan(self.feed, self.bundle, POLICY)
        extra.unlink()
        (self.root / "alias").hardlink_to(self.bundle / "Flint-0.2.24-arm64.apk")
        before = self.snapshot()
        with self.assertRaisesRegex(ValueError, "non-linked"):
            publisher.plan(self.feed, self.bundle, POLICY)
        self.assertEqual(self.snapshot(), before)

    def test_missing_rollback_payload_cannot_be_ignored_during_preflight(self):
        old = self.feed / "releases" / "0.2.23" / "Flint-0.2.23-arm64.apk"
        old.unlink()
        before = self.snapshot()
        with self.assertRaisesRegex(ValueError, "contents differ"):
            publisher.plan(self.feed, self.bundle, POLICY)
        self.assertEqual(self.snapshot(), before)

    def test_manifest_limit_applies_before_decoding(self):
        self.assertEqual(publisher.load(b"{}" + b" " * 16382), {})
        with self.assertRaisesRegex(ValueError, "client bound"):
            publisher.load(b"{}" + b" " * 16383)

    def test_feed_changed_between_digest_and_read_is_rejected(self):
        manifest = self.feed / publisher.MANIFEST
        digest = publisher.digest

        def concurrent_update(path):
            previous = digest(path)
            if path == manifest:
                manifest.write_bytes(manifest.read_bytes() + b"\n")
            return previous

        with mock.patch.object(publisher, "digest", side_effect=concurrent_update):
            with self.assertRaisesRegex(ValueError, "metadata changed during read"):
                publisher.plan(self.feed, self.bundle, POLICY)
        self.assertTrue(manifest.read_bytes().endswith(b"\n"))
        self.assertFalse((self.feed / "releases" / "0.2.24").exists())

    def test_directory_aliases_and_file_paths_are_not_immutable_release_directories(self):
        raw = (self.bundle / publisher.MANIFEST).read_bytes()
        for directory in (self.feed / ".." / "bundle", self.bundle / publisher.MANIFEST):
            with self.subTest(directory=directory), self.assertRaisesRegex(ValueError, "Unsafe release"):
                publisher.exact_release(directory, raw, publisher.load(raw), POLICY)

    def test_same_size_payload_substitution_and_reformatted_manifest_are_detected(self):
        payload = self.bundle / "Flint-0.2.24-arm64.apk"
        original = payload.read_bytes()
        payload.write_bytes(original[::-1])
        with self.assertRaisesRegex(ValueError, "Release bytes differ"):
            publisher.plan(self.feed, self.bundle, POLICY)
        payload.write_bytes(original)
        archived = self.feed / "releases" / "0.2.23" / publisher.MANIFEST
        archived.write_bytes(archived.read_bytes() + b"\n")
        with self.assertRaisesRegex(ValueError, "Release bytes differ"):
            publisher.plan(self.feed, self.bundle, POLICY)

    def test_metadata_writes_are_exclusive_and_never_truncate_existing_rollback(self):
        backup = self.root / "rollback.json"
        original = (self.feed / publisher.MANIFEST).read_bytes()
        publisher.write_new(backup, original)
        with self.assertRaises(FileExistsError):
            publisher.write_new(backup, b"different")
        self.assertEqual(backup.read_bytes(), original)

    def test_directory_sync_closes_descriptor_on_fsync_failure(self):
        shim = mock.Mock(O_RDONLY=0, O_DIRECTORY=1, O_NOFOLLOW=2)
        shim.open.return_value = 41
        shim.fsync.side_effect = OSError("disk unavailable")
        with mock.patch.object(publisher, "os", shim), self.assertRaisesRegex(OSError, "disk"):
            publisher.sync(self.feed)
        shim.open.assert_called_once_with(self.feed, 3)
        shim.close.assert_called_once_with(41)

    def cli(self, *args, policy=POLICY):
        def local_path(value):
            if value == POLICY["feedDirectory"]:
                return self.feed
            return Path(value)

        (self.root / "release-policy.json").write_text(json.dumps(policy), encoding="utf-8")
        output = io.StringIO()
        with (
            mock.patch.object(publisher, "__file__", str(self.root / "publish-android.py")),
            mock.patch.object(publisher, "Path", local_path),
            mock.patch.object(publisher, "repair_legacy_feed_ownership"),
            mock.patch.object(publisher, "trusted"),
            mock.patch.object(publisher, "activate", side_effect=AssertionError("unexpected activation")),
            mock.patch.object(sys, "argv", ["publish-android.py", *args]),
            redirect_stdout(output),
        ):
            publisher.main()
        return json.loads(output.getvalue())

    def test_inspect_returns_current_manifest_identity_and_dry_run_preserves_both_releases(self):
        current = (self.feed / publisher.MANIFEST).read_bytes()
        before = self.snapshot()
        self.assertEqual(self.cli("--mode", "Inspect"), {
            "version": "0.2.23", "version_code": 20223, "sha256": hashlib.sha256(current).hexdigest(),
        })
        result = self.cli("--bundle", str(self.bundle))
        self.assertEqual(result, {
            "result": "PASS", "mode": "DryRun", "version": "0.2.24", "already_published": False,
            "previous": "0.2.23", "rollback_retained": True,
        })
        retry = self.cli("--bundle", str(self.feed / "releases" / "0.2.23"))
        self.assertTrue(retry["already_published"])
        self.assertEqual(self.snapshot(), {**before, Path("release-policy.json"): json.dumps(POLICY).encode()})

    def test_cli_rejects_modified_contract_and_noncanonical_handoffs(self):
        for field in ("feedDirectory", "origin"):
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "feed contract"):
                self.cli("--mode", "Inspect", policy={**POLICY, field: "unexpected"})
        for args in ((), ("--bundle", "relative"), ("--bundle", str(self.feed / ".." / "bundle"))):
            with self.subTest(args=args), self.assertRaisesRegex(ValueError, "absolute handoff"):
                self.cli(*args)

    def test_cli_rejects_mismatched_hash_and_malformed_source_sha_before_activation(self):
        args = ["--mode", "Publish", "--bundle", str(self.bundle)]
        with self.assertRaisesRegex(ValueError, "verified handoff hash"):
            self.cli(*args, "--candidate-sha256", "0" * 64, "--release-sha", "a" * 40)
        candidate = (self.bundle / publisher.MANIFEST).read_bytes()
        for sha in ("", "b" * 39, "C" * 40, "z" * 40, "d" * 41):
            with self.subTest(sha=sha), self.assertRaisesRegex(ValueError, "Full release SHA"):
                self.cli(*args, "--candidate-sha256", hashlib.sha256(candidate).hexdigest(), "--release-sha", sha)

    def test_only_exact_legacy_owner_on_safe_directory_is_promoted(self):
        # Supply metadata only for the two real temporary directories. Do not query host accounts.
        accounts = mock.Mock()
        accounts.getpwnam.return_value = SimpleNamespace(pw_uid=42)
        platform = mock.Mock()
        stat_path = Path.stat
        for runtime, owner, mode, parent, parent_mode, permitted in (
            (0, 42, 0o755, 0, 0o755, True),
            (1, 42, 0o755, 0, 0o755, False),
            (0, 43, 0o755, 0, 0o755, False),
            (0, 42, 0o775, 0, 0o755, False),
            (0, 42, 0o755, 1, 0o755, False),
            (0, 42, 0o755, 0, 0o757, False),
        ):
            def metadata(path, **kwargs):
                if path in (self.feed, self.root):
                    uid, permissions = (owner, mode) if path == self.feed else (parent, parent_mode)
                    return SimpleNamespace(st_mode=stat.S_IFDIR | permissions, st_uid=uid, st_gid=17)
                return stat_path(path, **kwargs)

            platform.geteuid.return_value = runtime
            platform.chown.reset_mock()
            with (
                self.subTest(runtime=runtime, owner=owner, mode=mode, parent=parent, parent_mode=parent_mode),
                mock.patch.object(Path, "stat", metadata),
                mock.patch.object(publisher, "os", platform),
                mock.patch.object(publisher, "pwd", accounts),
            ):
                publisher.repair_legacy_feed_ownership(self.feed)
                if permitted:
                    platform.chown.assert_called_once_with(self.feed, 0, 17)
                else:
                    platform.chown.assert_not_called()

    def test_missing_legacy_account_never_changes_directory_ownership(self):
        platform = mock.Mock()
        platform.geteuid.return_value = 0
        accounts = mock.Mock()
        accounts.getpwnam.side_effect = KeyError("unknown account")
        with mock.patch.object(publisher, "os", platform), mock.patch.object(publisher, "pwd", accounts):
            publisher.repair_legacy_feed_ownership(self.feed)
        accounts.getpwnam.assert_called_once_with("flintprod")
        platform.chown.assert_not_called()

    def test_feed_directories_require_root_and_no_group_or_world_write_access(self):
        for uid, mode in ((0, 0o755), (1, 0o755), (0, 0o775), (0, 0o757)):
            info = SimpleNamespace(st_uid=uid, st_mode=stat.S_IFDIR | mode)
            with self.subTest(uid=uid, mode=mode), mock.patch.object(Path, "stat", return_value=info):
                if uid or mode != 0o755:
                    with self.assertRaisesRegex(ValueError, "Untrusted feed"):
                        publisher.trusted(self.feed)
                else:
                    publisher.trusted(self.feed)
                    with self.assertRaisesRegex(ValueError, "Untrusted feed"):
                        publisher.trusted(self.feed / ".." / "feed")

    def isolate_activation(self):
        # Keep plan, digest and byte comparisons real. Replace privileged interfaces at the
        # publisher boundary; neither a web root nor a system lock is opened by these tests.
        self.native = self.root / "native-update-manifest.json"
        self.native.write_bytes(b"untouched desktop feed")
        self.history = self.root / "metadata-history"
        self.history.mkdir()
        self.ledger = self.root / "private-state" / "android-release-state.json"
        self.web_info = SimpleNamespace(st_uid=1000, st_gid=1001, st_mode=stat.S_IFDIR | 0o755)
        self.lock_info = SimpleNamespace(st_uid=0, st_mode=stat.S_IFREG | 0o600, st_nlink=1)
        self.fs = mock.Mock(O_RDONLY=0, O_DIRECTORY=1, O_NOFOLLOW=2, O_CREAT=4, O_RDWR=8)
        self.fs.geteuid.return_value = 0
        self.fs.open.side_effect = lambda path, *_: {
            "/var/www/html": 11, self.feed / ".publication.lock": 12,
        }[path]
        self.fs.fstat.side_effect = lambda fd: {11: self.web_info, 12: self.lock_info}[fd]
        self.fs.fsencode.side_effect = os.fsencode
        self.fs.fsync.side_effect = os.fsync
        self.fs.replace.side_effect = AssertionError("unexpected metadata swap")
        self.libc = mock.Mock()
        self.libc.renameat2.side_effect = AssertionError("unexpected directory installation")
        self.locks = mock.Mock(LOCK_EX=2, LOCK_NB=4)
        patches = ExitStack()
        self.addCleanup(patches.close)
        patches.enter_context(mock.patch.dict(sys.modules, {"fcntl": self.locks}))
        patches.enter_context(mock.patch.object(publisher, "STATE_PATH", self.ledger))
        patches.enter_context(mock.patch.object(publisher, "os", self.fs))
        ffi = mock.Mock(wraps=ctypes)
        ffi.CDLL = mock.Mock(return_value=self.libc)
        patches.enter_context(mock.patch.object(publisher, "ctypes", ffi))
        patches.enter_context(mock.patch.object(publisher, "sync"))
        patches.enter_context(mock.patch.object(publisher, "trusted", side_effect=self.assert_local_directory))
        return publisher.plan(self.feed, self.bundle, POLICY)

    def assert_local_directory(self, path):
        self.assertTrue(path.resolve().is_relative_to(self.root))
        self.assertTrue(path.is_dir())

    def assert_released(self):
        self.assertEqual(self.fs.close.call_args_list, [mock.call(12), mock.call(11)])
        self.assertEqual(self.fs.fchown.call_args_list, [mock.call(11, 0, 1001), mock.call(11, 1000, 1001)])
        self.fs.replace.assert_not_called()
        self.assertEqual(self.native.read_bytes(), b"untouched desktop feed")

    def test_non_root_and_missing_atomic_rename_fail_before_web_parent_open(self):
        state = self.isolate_activation()
        self.fs.geteuid.return_value = 500
        with self.assertRaisesRegex(ValueError, "sudo authorization"):
            publisher.activate(self.feed, self.bundle, POLICY, state)
        self.fs.geteuid.return_value = 0
        del self.libc.renameat2
        with self.assertRaisesRegex(ValueError, "renameat2"):
            publisher.activate(self.feed, self.bundle, POLICY, state)
        self.fs.open.assert_not_called()

    def test_web_parent_identity_mismatch_closes_without_changing_owner(self):
        state = self.isolate_activation()
        self.web_info.st_gid = 1000
        with self.assertRaisesRegex(ValueError, "web-parent ownership"):
            publisher.activate(self.feed, self.bundle, POLICY, state)
        self.fs.close.assert_called_once_with(11)
        self.fs.fchown.assert_not_called()
        self.locks.flock.assert_not_called()

    def test_shared_lock_inode_is_rejected_before_locking_and_restores_parent(self):
        state = self.isolate_activation()
        self.lock_info.st_nlink = 2
        with self.assertRaisesRegex(ValueError, "Unsafe publication lock"):
            publisher.activate(self.feed, self.bundle, POLICY, state)
        self.locks.flock.assert_not_called()
        self.assert_released()

    def test_locked_feed_reports_contention_without_writes_or_descriptor_leaks(self):
        state = self.isolate_activation()
        before = self.snapshot()
        self.locks.flock.side_effect = BlockingIOError("other writer")
        with self.assertRaisesRegex(BlockingIOError, "other writer"):
            publisher.activate(self.feed, self.bundle, POLICY, state)
        self.locks.flock.assert_called_once_with(12, self.locks.LOCK_EX | self.locks.LOCK_NB)
        self.assert_released()
        self.assertEqual(self.snapshot(), before)

    def test_stale_feed_never_replaces_newer_metadata(self):
        state = self.isolate_activation()
        current = self.feed / publisher.MANIFEST
        current.write_bytes(state["current"] + b"\n")
        before = self.snapshot()
        with self.assertRaisesRegex(ValueError, "Stale CAS"):
            publisher.activate(self.feed, self.bundle, POLICY, state)
        self.assertEqual(self.snapshot(), before)
        self.assert_released()

    def test_changed_handoff_after_planning_fails_before_staging(self):
        state = self.isolate_activation()
        (self.bundle / publisher.MANIFEST).write_bytes(state["candidate"] + b"\n")
        before = self.snapshot()
        with self.assertRaisesRegex(ValueError, "Handoff/CAS changed"):
            publisher.activate(self.feed, self.bundle, POLICY, state)
        self.assertEqual(self.snapshot(), before)
        self.assert_released()

    def test_invalid_source_identity_does_not_create_ledger_directory(self):
        state = self.isolate_activation()
        with self.assertRaisesRegex(ValueError, "Invalid source SHA"):
            publisher.activate(self.feed, self.bundle, POLICY, state, "invalid")
        self.assertFalse(self.ledger.parent.exists())
        self.assert_released()

    def test_existing_source_sha_is_idempotent_only_for_matching_manifest_bytes(self):
        state = self.isolate_activation()
        sha = "a" * 40
        self.ledger.parent.mkdir()
        entry = {"version": "0.2.24", "manifest_sha256": hashlib.sha256(state["candidate"]).hexdigest()}
        self.ledger.write_text(json.dumps({"platforms": {"android": {sha: entry}}}))
        before = self.snapshot()
        result = publisher.activate(self.feed, self.bundle, POLICY, state, sha)
        self.assertEqual(result, {"duplicate": True, "version": "0.2.24"})
        self.assertEqual(self.snapshot(), before)
        self.assert_released()
        self.fs.close.reset_mock()
        self.fs.fchown.reset_mock()
        entry["manifest_sha256"] = "0" * 64
        self.ledger.write_text(json.dumps({"platforms": {"android": {sha: entry}}}))
        before = self.snapshot()
        with self.assertRaisesRegex(ValueError, "Release SHA already assigned"):
            publisher.activate(self.feed, self.bundle, POLICY, state, sha)
        self.assertEqual(self.snapshot(), before)
        self.assert_released()

    def test_retry_of_current_release_preserves_history_and_never_installs_a_directory(self):
        self.isolate_activation()
        bundle = self.feed / "releases" / "0.2.23"
        state = publisher.plan(self.feed, bundle, POLICY)
        before = self.snapshot()
        result = publisher.activate(self.feed, bundle, POLICY, state)
        self.assertEqual(result, {"duplicate": True, "version": "0.2.23"})
        self.assertEqual(self.snapshot(), before)
        self.assert_released()

    def test_concurrent_destination_creation_preserves_the_winning_release(self):
        state = self.isolate_activation()

        def competing_writer(src_fd, source, dst_fd, target, flags):
            self.assertEqual((src_fd, dst_fd, flags), (-100, -100, 1))
            self.assertEqual(target, os.fsencode(state["target"]))
            stage = Path(os.fsdecode(source))
            self.assertEqual(stage.parent, state["target"].parent)
            self.assertEqual((stage / publisher.MANIFEST).read_bytes(), state["candidate"])
            self.release(state["target"], "0.2.24", 20224, b"winner")
            return -1

        self.libc.renameat2.side_effect = competing_writer
        with self.assertRaisesRegex(ValueError, "destination appeared"):
            publisher.activate(self.feed, self.bundle, POLICY, state)
        self.assertEqual((state["target"] / "Flint-0.2.24-arm64.apk").read_bytes(), b"winner")
        self.assertEqual((self.feed / publisher.MANIFEST).read_bytes(), state["current"])
        self.assert_released()

    def test_rollback_collision_stops_existing_target_retry_before_metadata_swap(self):
        state = self.isolate_activation()
        self.release(state["target"], "0.2.24", 20224)
        backup = self.history / f"mobile-0.2.23-{state['current_hash']}.json"
        backup.write_bytes(b"other metadata")
        before = self.snapshot()
        with self.assertRaisesRegex(ValueError, "Rollback backup collision"):
            publisher.activate(self.feed, self.bundle, POLICY, state)
        self.assertEqual(self.snapshot(), before)
        self.assert_released()

    def test_late_cas_race_retains_exact_rollback_and_newer_feed(self):
        state = self.isolate_activation()
        self.release(state["target"], "0.2.24", 20224)
        write_new = publisher.write_new

        def race(path, data):
            write_new(path, data)
            if path.parent == self.feed:
                (self.feed / publisher.MANIFEST).write_bytes(b"newer metadata")

        with mock.patch.object(publisher, "write_new", side_effect=race):
            with self.assertRaisesRegex(ValueError, "immutable files retained"):
                publisher.activate(self.feed, self.bundle, POLICY, state)
        backup = self.history / f"mobile-0.2.23-{state['current_hash']}.json"
        self.assertEqual(backup.read_bytes(), state["current"])
        self.assertEqual((self.feed / publisher.MANIFEST).read_bytes(), b"newer metadata")
        self.assertEqual((state["target"] / publisher.MANIFEST).read_bytes(), state["candidate"])
        self.assert_released()

    @unittest.skipUnless(sys.platform == 'linux' and hasattr(os, 'geteuid') and os.geteuid() == 0
                         and hasattr(ctypes.CDLL(None), 'renameat2')
                         and os.environ.get('FLINT_PUBLISH_FIXTURE') == '1',
                         'Requires explicitly isolated root container with /var/www tmpfs')
    def test_atomic_activation_retry_cas_and_rollback(self):
        # Fail before touching an existing web root, even if run by mistake.
        web = Path('/var/www/html')
        self.assertFalse(web.exists(), 'Only an empty isolated container is permitted')
        web.mkdir(parents=True, mode=0o755)
        os.chown(web, 1000, 1001)
        self.feed = web / 'orbitchat-native' / 'android'
        old = self.release(self.feed / 'releases' / '0.2.23', '0.2.23', 20223)
        (self.feed / publisher.MANIFEST).write_bytes(old)
        (self.feed.parent / 'metadata-history').mkdir()
        native = self.feed.parent / 'native-update-manifest.json'
        native.write_bytes(b'desktop-feed-must-not-change')
        state = publisher.plan(self.feed, self.bundle, POLICY)
        publisher.activate(self.feed, self.bundle, POLICY, state)
        self.assertEqual(publisher.load((self.feed / publisher.MANIFEST).read_bytes())['version'], '0.2.24')
        self.assertEqual((self.feed / 'releases' / '0.2.23' / publisher.MANIFEST).read_bytes(), old)
        backups = list((self.feed.parent / 'metadata-history').glob('mobile-*.json'))
        self.assertEqual(len(backups), 1)
        self.assertEqual(backups[0].read_bytes(), old)
        retry = publisher.plan(self.feed, self.bundle, POLICY)
        self.assertTrue(retry['same'])
        publisher.activate(self.feed, self.bundle, POLICY, retry)
        with self.assertRaisesRegex(ValueError, 'Stale CAS'):
            publisher.activate(self.feed, self.bundle, POLICY, state)
        info = web.stat()
        self.assertEqual((info.st_uid, info.st_gid, stat.S_IMODE(info.st_mode)), (1000, 1001, 0o755))
        self.assertEqual(native.read_bytes(), b'desktop-feed-must-not-change')
        bundle = self.root / 'next-bundle'
        self.release(bundle, '0.2.25', 20225)
        planned = publisher.plan(self.feed, bundle, POLICY)
        with (bundle / publisher.MANIFEST).open('ab') as stream:
            stream.write(b'\n')
        with self.assertRaisesRegex(ValueError, 'Handoff/CAS changed'):
            publisher.activate(self.feed, bundle, POLICY, planned)
        os.chmod(self.feed.parent, 0o777)
        with self.assertRaisesRegex(ValueError, 'Untrusted feed'):
            publisher.activate(self.feed, self.bundle, POLICY, retry)
        self.assertEqual(web.stat().st_uid, 1000, 'Parent ownership must be restored on failure too')


if __name__ == "__main__":
    unittest.main()
