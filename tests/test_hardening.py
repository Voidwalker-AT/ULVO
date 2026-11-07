import ast
import pathlib
import subprocess
import tomllib
import unittest
import stat
import uuid
from types import SimpleNamespace
from unittest.mock import patch
from repo_guard import repository_root, guarded_path, fresh_directory, write_new

ROOT = repository_root(__file__)


class HardeningTests(unittest.TestCase):
    _created_fixtures = []

    @classmethod
    def setUpClass(cls):
        # Ensure tests/tmp root exists without clearing other processes' fixtures
        guarded_path(ROOT, 'tests/tmp').mkdir(exist_ok=True)
        cls._created_fixtures = []

    @classmethod
    def tearDownClass(cls):
        import shutil
        # Fixture-specific ownership: safely remove only fixtures created by this test class
        for fixture_path in cls._created_fixtures:
            try:
                p = guarded_path(ROOT, fixture_path)
                if p.is_dir():
                    shutil.rmtree(p, ignore_errors=True)
                elif p.is_file():
                    p.unlink(missing_ok=True)
            except Exception:
                pass

    def test_relocated_root_and_missing_sentinel(self):
        base = fresh_directory(ROOT, f'tests/tmp/relocated-{uuid.uuid4().hex}')
        self._created_fixtures.append(base)
        for part in ('tests', '.git'):
            guarded_path(ROOT, base / part).mkdir()
        write_new(ROOT, base / 'Cargo.toml', (ROOT / 'Cargo.toml').read_text())
        write_new(ROOT, base / 'Cargo.lock', '')
        write_new(ROOT, base / 'tests/helper.py', '')
        self.assertEqual(repository_root(base / 'tests/helper.py'), base)
        with self.assertRaises(RuntimeError):
            repository_root(base / 'absent/helper.py')

    def test_escape_rejected(self):
        with self.assertRaises(RuntimeError):
            guarded_path(ROOT, ROOT.parent / 'outside.txt')
        with self.assertRaises(RuntimeError):
            guarded_path(ROOT, 'docs/../outside.txt')

    def test_link_and_collision_rejected(self):
        out = fresh_directory(ROOT, f'tests/tmp/guard-case-{uuid.uuid4().hex}')
        self._created_fixtures.append(out)
        write_new(ROOT, out / 'file.txt', 'preserve')
        with self.assertRaises(FileExistsError):
            write_new(ROOT, out / 'file.txt', 'overwrite')
        with self.assertRaises(FileExistsError):
            fresh_directory(ROOT, out)
        link = guarded_path(ROOT, out / 'linked')
        with patch.object(pathlib.Path, 'lstat', return_value=SimpleNamespace(st_mode=stat.S_IFLNK)):
            with self.assertRaises(RuntimeError):
                guarded_path(ROOT, link)
        self.assertEqual((out / 'file.txt').read_text(), 'preserve')

    def test_ignore_rules(self):
        paths = ['target/test', 'crates/ulvo-core/target/test', '__pycache__/x.pyc',
                 'tests/__pycache__/x.pyc', 'tests/x.pyo', '.cargo-local/test', 'target-local/test']
        proc = subprocess.run(['git', '-C', str(ROOT), 'check-ignore', *paths],
                              capture_output=True, text=True, check=True)
        self.assertEqual(set(proc.stdout.splitlines()), set(paths))

    def test_helpers_parse_and_no_automatic_verify(self):
        for name in ('validate.py', 'report.py', 'repo_guard.py'):
            text = (ROOT / 'tests' / name).read_text()
            ast.parse(text)
            self.assertNotIn('/mnt/e/Workspace/Active/ULVO', text)
        self.assertNotIn("'--verify'", (ROOT / 'tests/validate.py').read_text())

    def test_historical_report_dependency_table_matches_its_lock(self):
        report = (ROOT / 'docs/PHASE0_IMPLEMENTATION_REPORT.md').read_text()
        # The immutable Phase 0 report describes this recorded source revision,
        # not today's seven-crate/Tauri lock. Keep every original row assertion.
        revision = 'ba94498505305a0e8e2d022f1fdb6edb7ea6b0f9'
        lock = subprocess.check_output(['git', '-C', str(ROOT), 'show',
                                        f'{revision}:Cargo.lock'], text=True)
        packages = tomllib.loads(lock)['package']
        for p in packages:
            self.assertIn(f'| {p["name"]} | {p["version"]} |', report)
        self.assertIn('`docs/evidence/13-git-review.txt`', report)

    def test_guard_rejects_wrong_workspace_members(self):
        base = fresh_directory(ROOT, f'tests/tmp/wrong-workspace-{uuid.uuid4().hex}')
        self._created_fixtures.append(base)
        for part in ('tests', '.git'):
            guarded_path(ROOT, base / part).mkdir()
        write_new(ROOT, base / 'Cargo.toml', '[workspace]\nmembers=[]\n')
        write_new(ROOT, base / 'Cargo.lock', '')
        write_new(ROOT, base / 'tests/helper.py', '')
        with self.assertRaisesRegex(RuntimeError, 'expected ULVO workspace'):
            repository_root(base / 'tests/helper.py')

    def test_current_workspace_packages_and_registry_checksums_match_lock(self):
        manifest = tomllib.loads((ROOT / 'Cargo.toml').read_text())
        packages = tomllib.loads((ROOT / 'Cargo.lock').read_text())['package']
        for member in manifest['workspace']['members']:
            package = tomllib.loads((ROOT / member / 'Cargo.toml').read_text())['package']
            version = package['version']
            if isinstance(version, dict) and version.get('workspace'):
                version = manifest['workspace']['package']['version']
            self.assertTrue(any(p['name'] == package['name'] and p['version'] == version
                                and 'source' not in p for p in packages), member)
        for package in packages:
            if package.get('source', '').startswith('registry+'):
                self.assertRegex(package.get('checksum', ''), r'^[a-f0-9]{64}$')


if __name__ == '__main__':
    unittest.main(verbosity=2)
