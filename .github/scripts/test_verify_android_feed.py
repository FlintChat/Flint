import hashlib
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch, Mock

import verify_android_feed as feed


class AndroidReadbackTests(unittest.TestCase):
    def setUp(self):
        self.payload = b"apk"
        self.meta = dict(schema=1, version="1.2.3", version_code=123,
                         package="dev.flint", abi="arm64-v8a", min_sdk=28,
                         apk_signer_sha256=feed.POLICY["signerSha256"],
                         bytes=len(self.payload), sha256=hashlib.sha256(self.payload).hexdigest(),
                         url=feed.FEED + "releases/1.2.3/Flint-1.2.3-arm64.apk")
        self.raw = json.dumps(self.meta).encode()
        self.env = patch.dict("os.environ", {"ANDROID_HOME": "/test-sdk"})
        self.env.start()
        self.addCleanup(self.env.stop)

    def verify(self, responses, actual):
        opener = Mock()
        opener.open.side_effect = [io.BytesIO(data) for data in responses]
        with patch("urllib.request.build_opener", return_value=opener), \
                patch.object(feed, "client_hash", return_value="expected"), \
                patch.object(feed, "apk_hash", return_value=actual):
            feed.verify()
        return [call.args[0] for call in opener.open.call_args_list]

    def test_verifies_both_manifests_payload_and_current_pointer(self):
        urls = self.verify([self.raw, self.raw, self.payload, self.raw], "expected")
        self.assertEqual(urls, [feed.FEED + feed.MANIFEST,
                                feed.FEED + "releases/1.2.3/" + feed.MANIFEST,
                                self.meta["url"], feed.FEED + feed.MANIFEST])

    def test_stale_missing_or_replaced_release_fails(self):
        for actual in [None, "old"]:
            with self.assertRaises(TimeoutError):
                self.verify([self.raw, self.raw, self.payload], actual)
        with self.assertRaises(TimeoutError):
            self.verify([self.raw, self.raw, self.payload, b"changed"], "expected")

    def test_inconsistent_feed_and_corrupt_apk_fail(self):
        for data in [[self.raw, b"other"], [self.raw, self.raw, b"bad"]]:
            with self.assertRaises(ValueError):
                self.verify(data, "expected")

    def test_untrusted_certificate_fails_before_resource_inspection(self):
        with patch("subprocess.check_output", return_value="Signer #1 certificate SHA-256 digest: bad") as tool:
            with self.assertRaisesRegex(ValueError, "signing certificate"):
                feed.apk_hash("fixture.apk", self.meta, Path("/test-sdk"))
            tool.assert_called_once()

    def test_client_hash_tracks_content_and_relative_names(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "build.gradle.kts").write_bytes(b"build")
            src = root / "src/main"
            src.mkdir(parents=True)
            file = src / "icon.xml"
            file.write_bytes(b"light")
            old = feed.client_hash(root)
            file.write_bytes(b"dark")
            new = feed.client_hash(root)
            self.assertNotEqual(old, new)
            file.rename(src / "icon_dark.xml")
            self.assertNotEqual(new, feed.client_hash(root))
