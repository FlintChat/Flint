import contextlib
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import shlex
import subprocess
import tarfile
import tempfile
import unittest
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location('packager', Path(__file__).with_name('package-arch.py'))
packager = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(packager)


class ArchPackageTests(unittest.TestCase):
    def fixture(self, root):
        stage = root / 'runtime'
        stage.mkdir()
        for name in ['flint', 'flint-update', 'LICENSE', 'THIRD-PARTY-NOTICES.md']:
            (stage / name).write_bytes(name.encode())
        (stage / 'screenshare.desktop').write_text((packager.ROOT / 'packaging/screenshare.desktop').read_text())
        (stage / 'build-identity.json').write_text(json.dumps({'application': {'version': '0.2.23'}, 'helper': {'version': '0.2.23'}}))
        (stage / 'licenses').mkdir()
        (stage / 'licenses' / 'notice').write_text('fixture license')
        return stage

    def test_both_variants_prepare_licenses_once_and_keep_inputs(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            stage = self.fixture(root)
            original_desktop = (stage / 'screenshare.desktop').read_text()
            seen = []
            def makepkg(command, cwd, check):
                self.assertEqual(command, ['makepkg', '--noconfirm', '--nodeps'])
                template = (cwd / 'PKGBUILD').read_text()
                name = 'orbitchat-rust' if cwd.name == 'bridge' else 'flint-chat'
                self.assertIn('pkgname=' + name, template)
                self.assertIn('pkgver=0.2.23', template)
                dependencies = next(line for line in template.splitlines() if line.startswith("depends=("))
                self.assertIn("'pipewire-audio'", dependencies, f"{name} must install pw-cat")
                self.assertNotIn('sha256sums=()', template)
                desktop = (cwd / 'screenshare.desktop').read_text()
                executable = 'orbitchat-rust' if cwd.name == 'bridge' else 'flint'
                self.assertIn(f'Exec=/usr/bin/{executable}\n', desktop)
                self.assertIn(f'TryExec=/usr/bin/{executable}\n', desktop)
                self.assertIn('Icon=flint\n', desktop)
                self.assertTrue((cwd / 'icons.tar').exists())
                seen.append((cwd / 'licenses.tar').stat().st_ino)
                (cwd / (name + '-0.2.23-1-x86_64.pkg.tar.zst')).write_bytes(b'fixture-package')
            with patch('sys.argv', ['package-arch.py', '--input', str(stage), '--output', str(root / 'packages'), '--with-updater-bridge']), patch.object(packager.subprocess, 'run', side_effect=makepkg), contextlib.redirect_stdout(io.StringIO()) as output:
                packager.main()
            self.assertEqual(len(json.loads(output.getvalue())['artifacts']), 2)
            self.assertEqual(seen[0], seen[1], 'Both variants must share one owned license archive')
            self.assertEqual((stage / 'screenshare.desktop').read_text(), original_desktop)

    def test_dry_run_no_output_or_makepkg(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            stage = self.fixture(root)
            with patch('sys.argv', ['package-arch.py', '--input', str(stage), '--output', str(root / 'packages'), '--dry-run']), patch.object(packager.subprocess, 'run') as build, contextlib.redirect_stdout(io.StringIO()):
                packager.main()
            build.assert_not_called()
            self.assertFalse((root / 'packages').exists())

    def test_existing_output_preserved(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            stage = self.fixture(root)
            with (
                patch('sys.argv', ['package-arch.py', '--input', str(stage), '--output', str(stage)]),
                patch.object(packager.subprocess, 'run') as build,
                self.assertRaises(SystemExit),
            ):
                packager.main()
            build.assert_not_called()
            self.assertTrue((stage / 'flint').exists())

    def test_invalid_or_diverging_versions_abort_before_creating_output(self):
        for app, helper in [('1.2.3', '1.2.4'), ('1.2', '1.2'), ('1.2.3-rc', '1.2.3-rc')]:
            with self.subTest(app=app, helper=helper), tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                stage = self.fixture(root)
                (stage / 'build-identity.json').write_text(json.dumps({
                    'application': {'version': app}, 'helper': {'version': helper},
                }))
                output = root / 'packages'
                with patch('sys.argv', ['package-arch.py', '--input', str(stage), '--output', str(output)]), \
                        patch.object(packager.subprocess, 'run') as build, \
                        self.assertRaisesRegex(SystemExit, 'staged versions'):
                    packager.main()
                build.assert_not_called()
                self.assertFalse(output.exists())

    def test_missing_and_ambiguous_build_products_never_publish_an_artifact(self):
        for products in [[], ['other.pkg.tar.zst'], ['flint-chat-1.pkg.tar.zst', 'flint-chat-2.pkg.tar.zst']]:
            with self.subTest(products=products), tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                stage = self.fixture(root)
                output = root / 'packages'

                def makepkg(command, cwd, check):
                    for name in products:
                        (cwd / name).write_bytes(b'candidate')

                with patch('sys.argv', ['package-arch.py', '--input', str(stage), '--output', str(output)]), \
                        patch.object(packager.subprocess, 'run', side_effect=makepkg), \
                        self.assertRaisesRegex(SystemExit, 'exactly one native package'):
                    packager.main()
                self.assertEqual(list(output.iterdir()), [])

    def test_concurrent_artifact_is_not_overwritten_or_receipted(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            stage = self.fixture(root)
            output = root / 'packages'
            name = 'flint-chat-0.2.23-1-x86_64.pkg.tar.zst'

            def makepkg(command, cwd, check):
                (cwd / name).write_bytes(b'candidate')
                (output / name).write_bytes(b'other writer')

            with patch('sys.argv', ['package-arch.py', '--input', str(stage), '--output', str(output)]), \
                    patch.object(packager.subprocess, 'run', side_effect=makepkg), \
                    contextlib.redirect_stdout(io.StringIO()) as log, self.assertRaises(FileExistsError):
                packager.main()
            self.assertEqual(log.getvalue(), '')
            self.assertEqual((output / name).read_bytes(), b'other writer')

    def test_bridge_failure_keeps_regular_artifact_without_claiming_pair_success(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            stage = self.fixture(root)
            original = (stage / 'screenshare.desktop').read_bytes()
            output = root / 'packages'
            regular = 'flint-chat-0.2.23-1-x86_64.pkg.tar.zst'
            workdirs = []

            def makepkg(command, cwd, check):
                self.assertTrue(check)
                workdirs.append(cwd)
                if cwd.name == 'bridge':
                    raise subprocess.CalledProcessError(2, command)
                (cwd / regular).write_bytes(b'regular package')

            args = ['package-arch.py', '--input', str(stage), '--output', str(output), '--with-updater-bridge']
            with patch('sys.argv', args), patch.object(packager.subprocess, 'run', side_effect=makepkg), \
                    contextlib.redirect_stdout(io.StringIO()) as log, self.assertRaises(subprocess.CalledProcessError):
                packager.main()
            self.assertEqual(log.getvalue(), '')
            self.assertEqual([path.name for path in workdirs], ['regular', 'bridge'])
            self.assertTrue(all(not path.exists() for path in workdirs))
            self.assertEqual(list(output.iterdir()), [output / regular])
            self.assertEqual((output / regular).read_bytes(), b'regular package')
            self.assertEqual((stage / 'screenshare.desktop').read_bytes(), original)

    def test_legacy_package_checksums_match_actual_archives_and_rewritten_desktop(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            stage = self.fixture(root)
            output = root / 'packages'
            name = 'orbitchat-rust-0.2.23-1-x86_64.pkg.tar.zst'
            package_bytes = b'A' * (1024 * 1024) + b'final bytes'

            def makepkg(command, cwd, check):
                recipe = (cwd / 'PKGBUILD').read_text().splitlines()
                sources = next(line for line in recipe if line.startswith('source=('))
                checksums = next(line for line in recipe if line.startswith('sha256sums=('))
                names = shlex.split(sources.removeprefix('source=(').removesuffix(')'))
                hashes = shlex.split(checksums.removeprefix('sha256sums=(').removesuffix(')'))
                self.assertEqual(hashes, [hashlib.sha256((cwd / item).read_bytes()).hexdigest() for item in names])
                self.assertNotEqual((cwd / 'screenshare.desktop').read_bytes(), (stage / 'screenshare.desktop').read_bytes())
                with tarfile.open(cwd / 'licenses.tar') as licenses:
                    self.assertEqual(licenses.extractfile('licenses/notice').read(), b'fixture license')
                with tarfile.open(cwd / 'icons.tar') as icons:
                    self.assertEqual(set(icons.getnames()), {
                        *(f'hicolor/{size}x{size}/apps/flint.png' for size in (16, 32, 48, 64, 128, 256, 512)),
                        'hicolor/scalable/apps/flint.svg',
                    })
                (cwd / name).write_bytes(package_bytes)

            args = ['package-arch.py', '--input', str(stage), '--output', str(output), '--legacy-updater']
            with patch('sys.argv', args), patch.object(packager.subprocess, 'run', side_effect=makepkg), \
                    contextlib.redirect_stdout(io.StringIO()) as log:
                packager.main()
            receipt = json.loads(log.getvalue())
            self.assertEqual(Path(receipt['artifact']), output / name)
            self.assertEqual(receipt['version'], '0.2.23')
            self.assertEqual(receipt['bytes'], len(package_bytes))
            self.assertEqual(receipt['sha256'], hashlib.sha256(package_bytes).hexdigest())
            self.assertEqual((output / name).read_bytes(), package_bytes)


if __name__ == '__main__':
    unittest.main()
