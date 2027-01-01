"""Behavioral tests for installer payload validation and compiler integration."""
import contextlib
import hashlib
import importlib.util
import io
import json
import os
import struct
import subprocess
import sys
import tempfile
import unittest
from types import SimpleNamespace
from unittest import mock
import zipfile
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("windows_installer", SCRIPTS / "build-windows-installer.py")
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)


def trust():
    return {"profile": "private-self-signed", "source": "https://example.org/native/", "keys": {"key": "public"},
            "windowsPublisher": {"name": "OrbitChat Private Release", "thumbprints": ["A" * 40], "requireTimestamp": False}}


def archive(root, *, version="1.2.3", identity_version=None, extra=None, mismatch=False, owned=None):
    cfg = trust()
    identity_hash = hashlib.sha256(json.dumps(cfg, sort_keys=True, separators=(",", ":")).encode()).hexdigest()
    identity = {"name": "OrbitChat", "version": identity_version or version, "runtime": "Rust", "javascript_runtime": False,
                "update_profile": cfg["profile"], "update_trust_identity": identity_hash, "update_trust_public": cfg}
    helper = {**identity, "name": "OrbitChat native updater", "installer_lifecycle": True}
    files = {"Flint.exe": b"MZapplication", "Flint-update.exe": b"MZhelper",
             "build-identity.json": json.dumps({"application": identity, "helper": helper}).encode(),
             "LICENSE": b"license", "msvcp140.dll": b"CRT1", "vcruntime140.dll": b"CRT2", "vcruntime140_1.dll": b"CRT3"}
    files.update(owned or {})
    marker = {"schema": 1, "name": "OrbitChat", "runtime": "Rust", "version": version,
              "files": [{"path": name, "size": len(data), "sha256": hashlib.sha256(data).hexdigest(), "executable": False}
                        for name, data in files.items()]}
    if mismatch:
        marker["files"][0]["sha256"] = "0" * 64
    files["native-install.json"] = json.dumps(marker).encode()
    package = root / "signed.zip"
    with zipfile.ZipFile(package, "w") as output:
        for name, data in files.items():
            output.writestr(name, data)
        if extra:
            output.writestr(extra, b"unowned")
    return package, cfg


class InstallerTests(unittest.TestCase):
    def test_source_drift_never_exports_a_runnable_installer(self):
        with tempfile.TemporaryDirectory() as temporary:
            root=Path(temporary)
            template=root/'template.iss';template.write_bytes(b'new source')
            setup_source=root/'compiled.exe';setup_source.write_bytes(b'MZsigned setup')
            uninstaller_source=root/'uninstall.exe';uninstaller_source.write_bytes(b'MZsigned uninstaller')
            output=root/'output';output.mkdir()
            receipt={'inputs':{'template.iss':hashlib.sha256(b'old source').hexdigest()}}
            with mock.patch.object(module,'REPOSITORY',root):
                with self.assertRaises(ValueError):
                    module.export_installer_files(receipt,setup_source,uninstaller_source,output/'Setup.exe',output/'Uninstall.exe')
            self.assertEqual(list(output.iterdir()),[])

    def test_payload_receipt_and_compilation_share_an_immutable_archive_snapshot(self):
        with tempfile.TemporaryDirectory() as temporary:
            package,cfg=archive(Path(temporary))
            original=package.read_bytes()
            snapshot,checksum=module.snapshot_package(package)
            package.write_bytes(b'concurrent replacement after inspection')
            files,version,_=module.inspect_package(snapshot,cfg)
            self.assertEqual(version,'1.2.3')
            self.assertEqual(files['LICENSE'],b'license')
            self.assertEqual(checksum,hashlib.sha256(original).hexdigest())

    def test_version_and_complete_payload_come_from_matching_native_identity(self):
        with tempfile.TemporaryDirectory() as temporary:
            package, cfg = archive(Path(temporary))
            files, version, identity = module.inspect_package(package, cfg)
            self.assertEqual(version, "1.2.3")
            self.assertEqual(files["LICENSE"], b"license")
            self.assertEqual(identity["application"]["version"], "1.2.3")

    def test_identity_version_trust_and_inventory_mismatches_fail_closed(self):
        for mutation in ["version", "trust", "hash"]:
            with self.subTest(mutation=mutation), tempfile.TemporaryDirectory() as temporary:
                package, cfg = archive(Path(temporary), identity_version="9.9.9" if mutation == "version" else None,
                                       mismatch=mutation == "hash")
                if mutation == "trust":
                    cfg["windowsPublisher"]["name"] = "Different Publisher"
                with self.assertRaises(ValueError):
                    module.inspect_package(package, cfg)

    def test_unknown_traversal_and_case_alias_entries_are_rejected(self):
        for name in ["operator.txt", "../outside", "flint.exe", "runtime/CON", "uninstall/unins000.exe", "{Exec('bad')}.txt"]:
            with self.subTest(name=name), tempfile.TemporaryDirectory() as temporary:
                package, cfg = archive(Path(temporary), extra=name)
                with self.assertRaises(ValueError):
                    module.inspect_package(package, cfg)

    def test_marker_duplicate_and_unknown_fields_are_rejected_before_compilation(self):
        for mutation in ["duplicate", "unknown"]:
            with self.subTest(mutation=mutation), tempfile.TemporaryDirectory() as temporary:
                package, cfg = archive(Path(temporary))
                with zipfile.ZipFile(package) as source:
                    files = {name: source.read(name) for name in source.namelist()}
                marker = files["native-install.json"].decode()
                if mutation == "duplicate":
                    marker = marker.replace('"schema": 1', '"schema": 1, "schema": 1')
                else:
                    value = json.loads(marker)
                    value["unowned_field"] = True
                    marker = json.dumps(value)
                files["native-install.json"] = marker.encode()
                with zipfile.ZipFile(package, "w") as output:
                    for name, data in files.items():
                        output.writestr(name, data)
                with self.assertRaises(ValueError):
                    module.inspect_package(package, cfg)

    def test_old_helper_identity_requires_explicit_compiler_smoke(self):
        with tempfile.TemporaryDirectory() as temporary:
            package, cfg = archive(Path(temporary))
            with zipfile.ZipFile(package) as source:
                files = {name: source.read(name) for name in source.namelist()}
            identity = json.loads(files["build-identity.json"])
            del identity["helper"]["installer_lifecycle"]
            files["build-identity.json"] = json.dumps(identity).encode()
            marker = json.loads(files["native-install.json"])
            for entry in marker["files"]:
                if entry["path"] == "build-identity.json":
                    entry["size"] = len(files["build-identity.json"])
                    entry["sha256"] = hashlib.sha256(files["build-identity.json"]).hexdigest()
            files["native-install.json"] = json.dumps(marker).encode()
            with zipfile.ZipFile(package, "w") as output:
                for name, data in files.items():
                    output.writestr(name, data)
            with self.assertRaises(ValueError):
                module.inspect_package(package, cfg)
            _, version, _ = module.inspect_package(package, cfg, require_installer_lifecycle=False)
            self.assertEqual(version, "1.2.3")

    def test_source_drift_after_compile_is_rejected_instead_of_receipted(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            file = root / "template.iss"
            file.write_bytes(b"checked source")
            receipt = {"inputs": {"template.iss": hashlib.sha256(b"checked source").hexdigest()}}
            with mock.patch.object(module, "REPOSITORY", root):
                module.verify_source_inputs(receipt)
                file.write_bytes(b"changed while compiling")
                with self.assertRaises(ValueError):
                    module.verify_source_inputs(receipt)

    def test_payload_receipt_binds_exact_source_receipt_bytes_not_another_json_encoding(self):
        with tempfile.TemporaryDirectory() as temporary:
            receipt = Path(temporary) / "source.json"
            checksum = module.save_source_receipt(receipt, {"schema": 1, "inputs": {"template.iss": "a" * 64}})
            self.assertEqual(checksum, hashlib.sha256(receipt.read_bytes()).hexdigest())

    def test_output_is_new_and_confined_to_native_artifacts(self):
        with tempfile.TemporaryDirectory() as temporary:
            native = Path(temporary) / "native"
            native.mkdir()
            output = native / "artifacts/new-installer"
            self.assertEqual(module.reserve_output(output, native), output)
            (output / "historical").write_bytes(b"preserve")
            with self.assertRaises(ValueError):
                module.reserve_output(output, native)
            self.assertEqual((output / "historical").read_bytes(), b"preserve")
            with self.assertRaises(ValueError):
                module.reserve_output(Path(temporary) / "outside", native)

    def test_existing_png_becomes_a_standard_single_image_ico_without_pixel_changes(self):
        png = (SCRIPTS.parent / "assets/flint-installer.png").read_bytes()
        ico = module.png_icon(png)
        self.assertEqual(struct.unpack("<HHH", ico[:6]), (0, 1, 1))
        size, offset = struct.unpack("<II", ico[14:22])
        self.assertEqual(ico[offset:offset + size], png)

    @unittest.skipUnless(os.name == "nt", "Existing Windows Inno compiler required")
    def test_real_template_compiles_without_creating_or_running_an_installer(self):
        compiler = Path("C:/Program Files (x86)/Inno Setup 6/ISCC.exe")
        self.assertTrue(compiler.is_file(), "Pinned existing compiler must be available")
        self.assertEqual(module.compiler_receipt(compiler)["reviewed_distribution_version"], "6.2.2")
        with tempfile.TemporaryDirectory() as temporary:
            stage = Path(temporary)
            package, cfg = archive(stage)
            files, version, _ = module.inspect_package(package, cfg)
            include = module.generate_inputs(stage, files, version, cfg)
            # Output-disabled compilation parses the actual production template.
            # This callback deliberately fails if the compiler tries to sign.
            fail_callback = subprocess.list2cmdline([sys.executable, "-c", "raise RuntimeError('No signing in syntax smoke')"]).replace('"', '$q') + " $f"
            output = subprocess.run([str(compiler), "/O-", "/J" + str(include), "/Sorbitchat=" + fail_callback,
                                     str(SCRIPTS.parent / "packaging/windows-installer.iss")], capture_output=True, text=True)
            self.assertEqual(output.returncode, 0, output.stdout + output.stderr)
            self.assertFalse(list((stage / "compiled").glob("*.exe")))


class InstallerPolicyTests(unittest.TestCase):
    def test_publisher_policy_normalizes_copies_and_enforces_production_timestamp(self):
        cfg = trust()
        cfg["windowsPublisher"]["thumbprints"] = ["b" * 40, "a" * 40, "B" * 40]
        normalized = module.public_configuration(cfg)
        self.assertEqual(normalized["windowsPublisher"]["thumbprints"], ["A" * 40, "B" * 40])
        self.assertEqual(cfg["windowsPublisher"]["thumbprints"][0], "b" * 40)
        cfg["profile"] = "production"
        with self.assertRaisesRegex(ValueError, "publisher policy"):
            module.public_configuration(cfg)
        cfg["windowsPublisher"]["requireTimestamp"] = True
        self.assertTrue(module.public_configuration(cfg)["windowsPublisher"]["requireTimestamp"])

    def test_invalid_profiles_fields_and_ambiguous_publisher_values_are_rejected(self):
        for config in [dict(trust(), profile="test"), dict(trust(), unknown=True)]:
            with self.subTest(config=config), self.assertRaises(ValueError):
                module.public_configuration(config)
        for key, value in [
            ("name", "Trailing "), ("name", "First\nSecond"), ("name", "a" * 257),
            ("requireTimestamp", 1), ("thumbprints", []), ("thumbprints", ["A" * 40] * 9),
            ("thumbprints", ["A" * 39]), ("thumbprints", ["G" * 40]),
        ]:
            cfg = trust()
            cfg["windowsPublisher"][key] = value
            with self.subTest(key=key, value=value), self.assertRaisesRegex(ValueError, "publisher policy"):
                module.public_configuration(cfg)

    def test_matching_archive_and_identity_still_require_canonical_release_version(self):
        for version in ["01.2.3", "1.02.3", "1.2.3-rc.1", "1.2.3+build", "1.2", "1." + "9" * 61 + ".3"]:
            with self.subTest(version=version), tempfile.TemporaryDirectory() as temp:
                package, cfg = archive(Path(temp), version=version)
                with self.assertRaisesRegex(ValueError, "canonical major.minor.patch"):
                    module.inspect_package(package, cfg)

    def test_owned_payload_names_must_also_be_safe_for_installer_template(self):
        for name, reason in [
            ("orbitchat.exe", "legacy desktop launcher"),
            ("licenses/café.txt", "ASCII managed namespace"),
            ("licenses/{app}.txt", "preprocessor delimiters"),
        ]:
            with self.subTest(name=name), tempfile.TemporaryDirectory() as temp:
                package, cfg = archive(Path(temp), owned={name: b"listed file"})
                with self.assertRaisesRegex(ValueError, reason):
                    module.inspect_package(package, cfg)

    def test_generated_inputs_bind_helper_bytes_and_preserve_nested_license_layout(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            cfg = trust()
            cfg["windowsPublisher"]["name"] = "O'Brien"
            files = {"Flint-update.exe": b"helper", "licenses/codec/notice": b"license"}
            include = module.generate_inputs(root, files, "1.2.3", cfg).read_text(encoding="utf-8")
            self.assertIn('#define PublisherMessage "O\'\'Brien"', include)
            self.assertIn('#define BootstrapSize0 "6"', include)
            self.assertIn(f'#define BootstrapHash0 "{hashlib.sha256(b"helper").hexdigest()}"', include)
            entries = (root / "payload-files.iss").read_text(encoding="utf-8").splitlines()
            license_entry, = [line for line in entries if "notice" in line]
            self.assertIn(r'DestDir: "{app}\runtime\licenses\codec"', license_entry)
            self.assertIn("uninsneveruninstall", license_entry)
            self.assertEqual((root / "payload/licenses/codec/notice").read_bytes(), b"license")
            self.assertEqual(sum("dontcopy" in line for line in entries), 1)
            with self.assertRaises(FileExistsError):
                module.generate_inputs(root, files, "1.2.3", cfg)

    def test_output_must_not_cross_a_parent_boundary_even_if_it_returns_to_artifacts(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            output = root / "artifacts/../artifacts/next"
            with self.assertRaisesRegex(ValueError, "Parent traversal"):
                module.reserve_output(output, root)
            self.assertFalse((root / "artifacts").exists())

    def test_source_receipt_creation_cannot_replace_existing_evidence(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "receipt.json"
            path.write_bytes(b"previous run")
            with self.assertRaises(FileExistsError):
                module.save_source_receipt(path, {"schema": 1})
            self.assertEqual(path.read_bytes(), b"previous run")

    def test_invalid_icon_dimensions_and_inno_control_characters_fail_before_compilation(self):
        header = b"\x89PNG\r\n\x1a\n" + struct.pack(">I", 13) + b"IHDR"
        for data in [b"invalid", header, header + struct.pack(">II", 0, 1), header + struct.pack(">II", 256, 257)]:
            with self.subTest(data=data), self.assertRaises(ValueError):
                module.png_icon(data)
        for character in ['"', "\r", "\n", "\x00"]:
            with self.subTest(character=character), self.assertRaisesRegex(ValueError, "preprocessor string"):
                module.iss_string("publisher" + character + "name")


class InstallerBuildTests(unittest.TestCase):
    """Exercise real receipt generation with disposable output and no external commands."""

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.builder = module.load_module("fixture_builder", SCRIPTS / "build-windows-installer.py")
        # Read real inputs but reserve output only under this test's artifact root.
        self.builder.reserve_output = lambda output, native: module.reserve_output(output, self.root)
        # Only the builder sees the Windows platform and this disposable environment.
        self.builder.os = SimpleNamespace(name="nt", environ={
            "SystemRoot": str(self.root / "Windows"),
            "SIGNING_CERTIFICATE_THUMBPRINT": "A" * 40,
            "SIGNING_CERTIFICATE_PASSWORD": "fixture",
            "SIGNING_CERTIFICATE_PFX_BASE64": "fixture",
            "ORBITCHAT_UPDATE_SIGNING_PKCS8_BASE64": "fixture",
        })
        self.package, cfg = archive(self.root)
        self.policy = self.root / "trust.json"
        self.policy.write_text(json.dumps(cfg), encoding="utf-8-sig")
        self.output = self.root / "artifacts/build"
        self.compiler = self.root / "ISCC.exe"
        self.authority = self.root / "authority.exe"
        self.compiler.write_bytes(b"fixture compiler")
        self.authority.write_bytes(b"fixture authority")
        self.head = "b" * 40
        self.dirty = ""
        self.compiler_hash = module.COMPILER_SHA256
        self.verified = []
        self.failure = None
        self.stdout = io.StringIO()

    def run_builder(self, *flags):
        argv = ["build-windows-installer.py", "--package", str(self.package),
                "--public-trust", str(self.policy), "--output", str(self.output),
                "--compiler", str(self.compiler), "--authority-tool", str(self.authority), *flags]
        with mock.patch.object(sys, "argv", argv), mock.patch.object(
            self.builder.subprocess, "run", side_effect=self.external_command
        ), contextlib.redirect_stdout(self.stdout):
            self.builder.main()

    def external_command(self, command, *, env, cwd, **kwargs):
        self.assertEqual(env["DISABLE_TELEMETRY"], "1")
        for key in ["SIGNING_CERTIFICATE_PASSWORD", "SIGNING_CERTIFICATE_PFX_BASE64",
                    "ORBITCHAT_UPDATE_SIGNING_PKCS8_BASE64"]:
            self.assertNotIn(key, env)
        self.assertEqual("SIGNING_CERTIFICATE_THUMBPRINT" in env, command[0] == str(self.compiler))
        if command[0] == "git":
            self.assertEqual(cwd, module.REPOSITORY)
            text = {("rev-parse", "HEAD"): self.head, ("status", "--porcelain"): self.dirty}[tuple(command[1:])]
        elif Path(command[0]).name == "powershell.exe":
            self.assertEqual(env["ORBITCHAT_INSTALLER_COMPILER"], str(self.compiler))
            text = json.dumps({"sha256": self.compiler_hash})
        elif command[0] == str(self.authority):
            self.assertEqual(command[1], "verify-windows-file")
            path = Path(command[command.index("--file") + 1])
            self.verified.append(path.read_bytes())
            if self.failure == path.name:
                return subprocess.CompletedProcess(command, 4, "", "authority rejected " + path.name)
            text = json.dumps({"fixture": path.name})
        elif command[0] == str(self.compiler):
            stage = Path(command[1].removeprefix("/J")).parent
            self.assertTrue((stage / "payload-files.iss").is_file())
            if self.failure == "compiler":
                return subprocess.CompletedProcess(command, 2, "compile failed", "")
            (stage / "compiled").mkdir()
            (stage / "compiled/Flint-Setup-1.2.3-x86_64.exe").write_bytes(b"fixture setup")
            if self.failure != "missing receipt":
                uninstaller = stage / "uninstaller.exe"
                uninstaller.write_bytes(b"fixture uninstaller")
                record = {"role": "uninstaller", "signed_artifact": str(uninstaller)}
                (self.output / "signing/fixture.json").write_text(json.dumps(record), encoding="utf-8")
            text = "fixture compiler log"
        else:
            self.fail(f"unexpected subprocess: {command[0]}")
        return subprocess.CompletedProcess(command, 0, text, "")

    def assert_no_export(self):
        self.assertEqual(self.stdout.getvalue(), "")
        self.assertEqual(list(self.output.glob("*.exe")), [])
        self.assertFalse((self.output / "installer-payload-receipt.json").exists())
        self.assertFalse((self.output / "SHA256SUMS.txt").exists())

    def test_non_windows_host_cannot_build_an_installer(self):
        self.builder.os.name = "posix"
        with self.assertRaisesRegex(RuntimeError, "requires Windows OS signature verification"):
            self.run_builder()
        self.assertFalse(self.output.exists())
        self.assertEqual(self.verified, [])

    def test_missing_compiler_is_rejected_before_authority_or_output(self):
        self.compiler.unlink()
        with self.assertRaisesRegex(ValueError, "existing pinned Inno"):
            self.run_builder()
        self.assertFalse(self.output.exists())
        self.assertEqual(self.verified, [])

    def test_source_sha_mismatch_and_dirty_final_source_prevent_staging(self):
        for invalid in ["short", "f" * 40]:
            with self.subTest(sha=invalid), self.assertRaisesRegex(ValueError, "current HEAD"):
                self.run_builder("--source-sha", invalid)
        self.dirty = " M packaging/windows-installer.iss"
        with self.assertRaisesRegex(ValueError, "must be clean"):
            self.run_builder()
        self.assertFalse(self.output.exists())

    def test_compiler_smoke_requires_explicit_probe_and_never_issues_final_receipts(self):
        with self.assertRaisesRegex(ValueError, "preparation-only"):
            self.run_builder("--compiler-smoke")
        self.assertFalse(self.output.exists())
        self.run_builder("--compiler-smoke", "--allow-dirty-source")
        for kind in ["source", "payload"]:
            receipt = json.loads((self.output / f"installer-{kind}-receipt.json").read_bytes())
            self.assertTrue(receipt["compiler_smoke_only"])
            self.assertTrue(receipt["preparation_only"])
        self.assertTrue(json.loads(self.stdout.getvalue())["preparation_only"])

    def test_policy_size_pin_and_authority_are_checked_before_reserving_output(self):
        policy = self.policy.read_bytes()
        self.policy.write_bytes(b" " * 65537)
        with self.assertRaisesRegex(ValueError, "bounded configuration"):
            self.run_builder()
        self.policy.write_bytes(policy)
        self.compiler_hash = "0" * 64
        with self.assertRaisesRegex(ValueError, "reviewed Inno"):
            self.run_builder()
        self.compiler_hash = module.COMPILER_SHA256
        self.authority.unlink()
        with self.assertRaisesRegex(ValueError, "release authority"):
            self.run_builder()
        self.assertFalse(self.output.exists())

    def test_compiler_failure_records_diagnostics_without_publishing(self):
        self.failure = "compiler"
        with self.assertRaisesRegex(RuntimeError, r"Command failed \(2\): compile failed"):
            self.run_builder()
        self.assertEqual(self.verified, [b"MZapplication", b"MZhelper"])
        self.assertIn("compile failed", (self.output / "build-failure.txt").read_text())
        self.assert_no_export()

    def test_failed_payload_verification_never_reaches_compiler(self):
        self.failure = "Flint-update.exe"
        with self.assertRaisesRegex(RuntimeError, "authority rejected Flint-update"):
            self.run_builder()
        self.assertFalse((self.output / "signing").exists())
        self.assert_no_export()

    def test_missing_callback_receipt_rejects_build_even_after_setup_verification(self):
        self.failure = "missing receipt"
        with self.assertRaisesRegex(ValueError, "did not sign its uninstaller"):
            self.run_builder()
        self.assertEqual(self.verified[-1], b"fixture setup")
        self.assert_no_export()

    def test_rejected_uninstaller_blocks_both_outputs(self):
        self.failure = "uninstaller.exe"
        with self.assertRaisesRegex(RuntimeError, "authority rejected uninstaller"):
            self.run_builder()
        self.assertEqual(self.verified[-2:], [b"fixture setup", b"fixture uninstaller"])
        self.assert_no_export()

    def test_receipts_bind_exported_bytes_source_inventory_and_archive(self):
        self.run_builder("--source-sha", self.head)
        self.assertFalse(json.loads(self.stdout.getvalue())["preparation_only"])
        source_bytes = (self.output / "installer-source-receipt.json").read_bytes()
        source = json.loads(source_bytes)
        self.assertEqual(source["source_sha"], self.head)
        self.assertTrue(source["clean"])
        self.assertEqual(len(source["inputs"]), 6)
        for name, digest in source["inputs"].items():
            self.assertEqual(digest, hashlib.sha256((module.REPOSITORY / name).read_bytes()).hexdigest())
        receipt = json.loads((self.output / "installer-payload-receipt.json").read_bytes())
        self.assertEqual(receipt["installer_source_receipt_sha256"], hashlib.sha256(source_bytes).hexdigest())
        self.assertEqual(receipt["payload_archive_sha256"], hashlib.sha256(self.package.read_bytes()).hexdigest())
        with zipfile.ZipFile(self.package) as package:
            self.assertEqual(receipt["native_marker_sha256"], hashlib.sha256(package.read("native-install.json")).hexdigest())
        self.assertEqual(self.verified, [b"MZapplication", b"MZhelper", b"fixture setup", b"fixture uninstaller"])
        sums = []
        for role, expected in [("setup", b"fixture setup"), ("uninstaller", b"fixture uninstaller")]:
            name = receipt[role]["file"]
            self.assertEqual((self.output / name).read_bytes(), expected)
            digest = hashlib.sha256(expected).hexdigest()
            self.assertEqual(receipt[role]["sha256"], digest)
            sums.append(f"{digest}  {name}")
        self.assertEqual((self.output / "SHA256SUMS.txt").read_text().splitlines(), sums)


class CallbackTests(unittest.TestCase):
    def test_exact_compiler_uninstaller_temp_is_signed_as_one_canonical_owned_executable(self):
        callback = module.load_module("installer_callback_test", SCRIPTS / "installer-sign-callback.py")
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "signed-cache").mkdir()
            (root / "receipts").mkdir()
            source = root / "signed-cache/uninst.e32.tmp"
            source.write_bytes(b"MZowned compiler bytes")
            policy = root / "public.json"
            policy.write_text(json.dumps(trust()))
            authority = root / "authority.exe"
            authority.write_bytes(b"MZauthority fixture")
            context = root / "context.json"
            context.write_text(json.dumps({"schema": 1, "version": "1.2.3", "working_directory": str(root),
                                           "public_trust": str(policy), "receipts": str(root / "receipts"),
                                           "signer": str(SCRIPTS / "windows-authenticode-sign.ps1"), "authority_tool": str(authority)}))

            def signer_double(command, *, environment, timeout):
                self.assertNotIn("SIGNING_CERTIFICATE_PFX_BASE64", environment)
                self.assertNotIn("SIGNING_CERTIFICATE_PASSWORD", environment)
                self.assertEqual(command[command.index("-InstallerRole") + 1], "uninstaller")
                inputs = list(Path(command[command.index("-InputDirectory") + 1]).iterdir())
                self.assertEqual([file.name for file in inputs], ["Flint-Uninstall-1.2.3-x86_64.exe"])
                inputs[0].write_bytes(b"MZowned compiler bytesSIGNED")
                receipt = {"executables": {inputs[0].name: {"status": "Valid", "size": 28,
                            "sha256": hashlib.sha256(b"MZowned compiler bytesSIGNED").hexdigest()}}}
                Path(command[command.index("-Output") + 1]).write_text(json.dumps(receipt))
                return ""

            with mock.patch.dict(os.environ, {"SIGNING_CERTIFICATE_THUMBPRINT": "A" * 40,
                                             "SIGNING_CERTIFICATE_PFX_BASE64": "test-only-secret",
                                             "SIGNING_CERTIFICATE_PASSWORD": "test-only-secret"}), \
                    mock.patch.object(callback.builder, "execute", side_effect=signer_double), \
                    mock.patch.object(callback.builder, "verify_windows_file", return_value={"status": "OS-valid"}), \
                    mock.patch.object(callback.shutil, "which", return_value="pwsh"):
                callback.sign_compiler_file(context, source)
            self.assertEqual(source.read_bytes(), b"MZowned compiler bytesSIGNED")
            records = list((root / "receipts").glob("*.json"))
            self.assertEqual(len(records), 1)
            receipt = json.loads(records[0].read_text())
            self.assertEqual(receipt["role"], "uninstaller")
            self.assertEqual(Path(receipt["signed_artifact"]).read_bytes(), b"MZowned compiler bytesSIGNED")


if __name__ == "__main__":
    unittest.main()
