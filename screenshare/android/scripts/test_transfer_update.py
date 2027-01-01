import hashlib
import io
import json
import os
from pathlib import Path
import runpy
import tempfile
import unittest
from unittest.mock import patch, Mock

transfer = runpy.run_path(str(Path(__file__).with_name("transfer-update.py")))
policy = transfer["policy"]


class TransferTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name).resolve()
        self.apk = b"fixture"
        self.meta = dict(schema=1, version="1.2.3", version_code=123, package=policy["package"],
                         abi=policy["abi"], min_sdk=policy["minSdk"], apk_signer_sha256=policy["signerSha256"],
                         bytes=len(self.apk), sha256=hashlib.sha256(self.apk).hexdigest(),
                         url=policy["origin"] + "android/releases/1.2.3/Flint-1.2.3-arm64.apk")

    def wire(self, payload):
        raw = json.dumps(self.meta).encode()
        return io.BytesIO(len(raw).to_bytes(4, "big") + ("a" * 40).encode() + raw + payload)

    def test_roundtrip(self):
        raw, meta, apk, release_sha = transfer["unpack"](self.wire(self.apk), self.folder)
        self.assertEqual(meta, self.meta)
        self.assertEqual(apk.read_bytes(), self.apk)
        self.assertEqual(release_sha, "a" * 40)
        self.assertEqual(transfer["inspect_bundle"](self.folder), (raw, meta, apk))

    def test_wrong_signer(self):
        self.meta["apk_signer_sha256"] = "0" * 64
        with self.assertRaises(ValueError):
            transfer["unpack"](self.wire(self.apk), self.folder)

    def test_invalid_framing_and_corruption(self):
        for stream in (io.BytesIO(b""), io.BytesIO(b"xxxx"), self.wire(b"tiny"),
                       self.wire(b"fixturE"), self.wire(self.apk + b"!")):
            with tempfile.TemporaryDirectory() as tmp, self.assertRaises(ValueError):
                transfer["unpack"](stream, Path(tmp).resolve())

    def test_readback(self):
        raw = json.dumps(self.meta).encode()
        with patch("urllib.request.build_opener") as factory:
            opener = Mock()
            factory.return_value = opener
            opener.open.side_effect = [io.BytesIO(data) for data in (raw, raw, self.apk, raw, raw, b"wrong")]
            transfer["readback"](raw, self.meta)
            with self.assertRaises(ValueError):
                transfer["readback"](raw, self.meta)

    def test_partial_headers_and_oversize_lengths_write_nothing(self):
        for size in (b"", b"\x00" * 3, (0).to_bytes(4, "big"), (16385).to_bytes(4, "big")):
            with self.subTest(header=size), self.assertRaisesRegex(ValueError, "metadata length"):
                transfer["unpack"](io.BytesIO(size), self.folder)
            self.assertEqual(list(self.folder.iterdir()), [])

    def test_invalid_revision_is_rejected_before_metadata_or_apk_is_written(self):
        for revision in (b"0" * 39, b"A" * 40, b"g" * 40, b"1" * 39 + b" "):
            stream = io.BytesIO((8).to_bytes(4, "big") + revision)
            with self.subTest(revision=revision), self.assertRaisesRegex(ValueError, "SHA framing"):
                transfer["unpack"](stream, self.folder)
            self.assertEqual(list(self.folder.iterdir()), [])

    def test_truncated_manifest_and_duplicate_field_cannot_create_output(self):
        for size, data, error in [(10, b"{}", "Truncated metadata"),
                                  (13, b'{"a":1,"a":2}', "Duplicate manifest field")]:
            stream = io.BytesIO(size.to_bytes(4, "big") + b"1" * 40 + data)
            with self.subTest(data=data), self.assertRaisesRegex(ValueError, error):
                transfer["unpack"](stream, self.folder)
            self.assertEqual(list(self.folder.iterdir()), [])

    def test_matching_size_and_name_do_not_authorize_an_existing_apk_overwrite(self):
        target = self.folder / "Flint-1.2.3-arm64.apk"
        target.write_bytes(b"earlier")
        with self.assertRaises(FileExistsError):
            transfer["unpack"](self.wire(self.apk), self.folder)
        self.assertEqual(target.read_bytes(), b"earlier")

    def test_readback_stops_at_the_first_manifest_mismatch(self):
        raw = json.dumps(self.meta).encode()
        with patch("urllib.request.build_opener") as factory:
            for index in (0, 1):
                opener = Mock()
                factory.return_value = opener
                opener.open.side_effect = [io.BytesIO(raw) for _ in range(index)] + [io.BytesIO(raw + b" ")]
                with self.subTest(index=index), self.assertRaisesRegex(ValueError, "manifest mismatch"):
                    transfer["readback"](raw, self.meta)
                self.assertEqual(opener.open.call_count, index + 1)
                factory.assert_called_with(transfer["NoRedirect"])
        with self.assertRaisesRegex(ValueError, "redirect"):
            transfer["NoRedirect"]().redirect_request()

    def test_send_binds_revision_and_exact_bytes_then_removes_temporary_paths(self):
        raw, meta, _, _ = transfer["unpack"](self.wire(self.apk), self.folder)
        revision = "f" * 40
        environment = {
            "FLINT_PUBLISH_HOST": "fixture.invalid",
            "FLINT_RELEASE_SHA": revision,
            "FLINT_ANDROID_SSH_KEY": "offline-placeholder",
            "FLINT_PUBLISH_KNOWN_HOSTS": "offline-hosts-placeholder",
        }
        paths = []

        def capture(command, *, input, check, timeout):
            self.assertEqual(command[0], "ssh")
            self.assertIn("-oStrictHostKeyChecking=yes", command)
            self.assertIn("-oIdentitiesOnly=yes", command)
            self.assertEqual(command[-2:], ["flint-android@fixture.invalid", "publish-android"])
            self.assertTrue(check)
            self.assertGreater(timeout, 0)
            self.assertEqual(input, len(raw).to_bytes(4, "big") + revision.encode() + raw + self.apk)
            paths.append(Path(command[command.index("-i") + 1]))
            paths.append(Path(next(arg.split("=", 1)[1] for arg in command if arg.startswith("-oUserKnownHostsFile="))))
            self.assertTrue(all(path.is_file() for path in paths))
            self.assertNotIn("FLINT_ANDROID_SSH_KEY", os.environ)

        with patch.dict(os.environ, environment, clear=True), patch("subprocess.run", side_effect=capture) as sender, \
                patch.dict(transfer["send"].__globals__, {"readback": Mock()}) as namespace, \
                patch("builtins.print"):
            transfer["send"](self.folder)
            sender.assert_called_once()
            namespace["readback"].assert_called_once_with(raw, meta)
        self.assertTrue(all(not path.exists() for path in paths))

    def test_invalid_release_target_cannot_reach_the_transport(self):
        transfer["unpack"](self.wire(self.apk), self.folder)
        with patch("subprocess.run") as sender, patch("urllib.request.build_opener") as opener:
            for host, sha, reason in [
                ("fixture.invalid", "short", "FLINT_RELEASE_SHA"),
                ("bad host", "1" * 40, "Invalid server name"),
            ]:
                with self.subTest(host=host), patch.dict(os.environ, {
                    "FLINT_PUBLISH_HOST": host, "FLINT_RELEASE_SHA": sha
                }, clear=True), self.assertRaisesRegex(ValueError, reason):
                    transfer["send"](self.folder)
            sender.assert_not_called()
            opener.assert_not_called()
