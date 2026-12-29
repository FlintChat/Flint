"""Run only in an isolated Linux user/mount namespace with a private tmpfs."""
import os
from pathlib import Path
import stat
import tempfile
import unittest
from unittest.mock import patch

from repair_android_feed import repair


@unittest.skipUnless(os.environ.get("FLINT_FEED_FIXTURE") == "1", "requires isolated fixture")
class RepairTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.web = Path(self.temp.name)
        self.fd = os.open(self.web, os.O_DIRECTORY)
        self.addCleanup(os.close, self.fd)
        self.native = self.web / "orbitchat-native"
        self.feed = self.native / "android"
        self.releases = self.feed / "releases"
        self.releases.mkdir(parents=True)
        for directory in (self.feed, self.releases):
            os.chown(directory, 1234, 5678)
        self.payload = self.releases / "retained.apk"
        self.payload.write_bytes(b"fixture")
        os.chown(self.payload, 1234, 5678)

    def test_inspect_handoff_and_retry(self):
        repair(self.fd, 1234)
        self.assertEqual(self.feed.stat().st_uid, 1234)
        self.assertEqual(self.releases.stat().st_uid, 1234)
        repair(self.fd, 1234, True)
        with patch("os.fchown") as change:
            repair(self.fd, 1234, True)
            change.assert_not_called()
        for directory in (self.feed, self.releases):
            info = directory.stat()
            self.assertEqual((info.st_uid, info.st_gid, stat.S_IMODE(info.st_mode)), (0, 5678, 0o755))
        self.assertEqual(self.payload.stat().st_uid, 1234)
        self.assertEqual(self.payload.read_bytes(), b"fixture")

    def test_unsafe_child_leaves_parent_untouched(self):
        self.releases.chmod(0o775)
        with self.assertRaises(ValueError):
            repair(self.fd, 1234, True)
        self.assertEqual(self.feed.stat().st_uid, 1234)

    def test_foreign_owner_rejected(self):
        os.chown(self.releases, 4321, -1)
        with self.assertRaises(ValueError):
            repair(self.fd, 1234, True)
        self.assertEqual(self.feed.stat().st_uid, 1234)

    def test_untrusted_parent_rejected(self):
        os.chown(self.native, 1234, -1)
        with self.assertRaises(ValueError):
            repair(self.fd, 1234, True)

    def test_link_rejected(self):
        self.releases.rename(self.feed / "original")
        self.releases.symlink_to("original")
        with self.assertRaises(OSError):
            repair(self.fd, 1234, True)
        self.assertEqual(self.feed.stat().st_uid, 1234)

    def test_second_change_failure_restores_parent(self):
        real = os.fchown
        def fail_child(fd, uid, gid):
            if os.path.samestat(os.fstat(fd), self.releases.stat()):
                raise OSError("fixture failure")
            real(fd, uid, gid)
        with patch("os.fchown", side_effect=fail_child), self.assertRaises(OSError):
            repair(self.fd, 1234, True)
        self.assertEqual(self.feed.stat().st_uid, 1234)
        self.assertEqual(self.releases.stat().st_uid, 1234)
