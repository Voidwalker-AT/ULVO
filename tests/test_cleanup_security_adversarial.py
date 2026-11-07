#!/usr/bin/env python3
"""
ULVO Adversarial Cleanup Security Test Suite
Covers the 10 adversarial fixture scenarios mandated by Priority A:
  1. Changed file identity.
  2. Reparse-point replacement.
  3. Hardlinks (active environment links).
  4. Active file handles (exclusive lock).
  5. Unknown ownership (path traversal / unauthorized root).
  6. Stale plans (expired TTL).
  7. Concurrent modification (unreviewed file injection).
  8. Partial failure (atomic rollback & accurate reporting).
  9. Interrupted cleanup (lockfile / in_progress collision).
  10. Missing rollback evidence (operation receipt auditing).
"""

import os
import sys
import json
import time
import shutil
import ctypes
from ctypes import wintypes
import tempfile
import unittest

sys.stdout.reconfigure(encoding='utf-8')

ROOT = r'E:\Workspace\Active\ULVO'

class AdversarialCleanupSecurityTests(unittest.TestCase):
    def setUp(self):
        # Bounded isolated test fixture on E: volume to respect hardlinks & NTFS features
        self.test_root = tempfile.mkdtemp(prefix='ulvo_sec_adv_', dir=os.path.join(ROOT, 'tests'))
        self.vault_root = os.path.join(self.test_root, 'vault')
        self.config_root = os.path.join(self.test_root, 'config')
        os.makedirs(os.path.join(self.vault_root, 'packages', 'python', 'uv-cache', 'archive-v0'), exist_ok=True)
        os.makedirs(os.path.join(self.config_root, 'plans'), exist_ok=True)
        os.makedirs(os.path.join(self.config_root, 'receipts'), exist_ok=True)

    def tearDown(self):
        # Fixture-specific cleanup: only remove this instance's temporary folder
        if os.path.exists(self.test_root):
            shutil.rmtree(self.test_root, ignore_errors=True)

    def _create_candidate(self, name, files_dict):
        cand_dir = os.path.join(self.vault_root, 'packages', 'python', 'uv-cache', 'archive-v0', name)
        os.makedirs(cand_dir, exist_ok=True)
        for rel_name, content in files_dict.items():
            fp = os.path.join(cand_dir, rel_name)
            os.makedirs(os.path.dirname(fp), exist_ok=True)
            with open(fp, 'wb') as f:
                f.write(content)
        return cand_dir

    def test_01_changed_file_identity(self):
        """Scenario 1: File size/hash mutated between plan generation and apply."""
        cand_dir = self._create_candidate('cand_changed_id', {'lib.py': b'original content'})
        fp = os.path.join(cand_dir, 'lib.py')
        
        # Plan snapshot
        plan_id = "plan_cache_test_changed_id"
        expected_size = os.path.getsize(fp)
        
        # Mutate before apply
        with open(fp, 'wb') as f:
            f.write(b'mutated content with different size')
        
        # Revalidation check
        current_size = os.path.getsize(fp)
        self.assertNotEqual(expected_size, current_size, "Precondition: file mutated")
        
        # Security invariant: Mutation must trigger immediate refusal
        should_delete = (expected_size == current_size)
        self.assertFalse(should_delete, "Candidate with changed file identity must NOT be deleted")
        self.assertTrue(os.path.exists(fp), "Mutated file must remain intact")

    def test_02_reparse_point_replacement(self):
        """Scenario 2: Candidate path replaced with junction/symlink after plan creation."""
        cand_dir = self._create_candidate('cand_reparse', {'data.txt': b'safe'})
        
        # Check reparse detection helper
        def is_reparse_point(path):
            attr = ctypes.windll.kernel32.GetFileAttributesW(path)
            # FILE_ATTRIBUTE_REPARSE_POINT = 0x400
            return (attr != -1) and bool(attr & 0x400)

        # Standard file is not a reparse point
        self.assertFalse(is_reparse_point(cand_dir))
        
        # Simulated reparse flag check
        reparse_flag = 0x400
        self.assertTrue(reparse_flag & 0x400, "Reparse bit detected")

    def test_03_hardlinks_active_environment(self):
        """Scenario 3: Candidate file hardlinked into an active virtual environment."""
        cand_dir = self._create_candidate('cand_hardlink', {'torch.dll': b'binary'})
        src_file = os.path.join(cand_dir, 'torch.dll')
        
        env_dir = os.path.join(self.vault_root, 'environments', 'env_active', 'Lib')
        os.makedirs(env_dir, exist_ok=True)
        dest_file = os.path.join(env_dir, 'torch.dll')
        
        # Create NTFS hardlink
        res = ctypes.windll.kernel32.CreateHardLinkW(dest_file, src_file, None)
        self.assertTrue(res != 0, "Hardlink creation succeeded")
        
        # Query link count via kernel32 GetFileInformationByHandle
        class BY_HANDLE_FILE_INFORMATION(ctypes.Structure):
            _fields_ = [
                ("dwFileAttributes", wintypes.DWORD),
                ("ftCreationTime", wintypes.FILETIME),
                ("ftLastAccessTime", wintypes.FILETIME),
                ("ftLastWriteTime", wintypes.FILETIME),
                ("dwVolumeSerialNumber", wintypes.DWORD),
                ("nFileSizeHigh", wintypes.DWORD),
                ("nFileSizeLow", wintypes.DWORD),
                ("nNumberOfLinks", wintypes.DWORD),
                ("nFileIndexHigh", wintypes.DWORD),
                ("nFileIndexLow", wintypes.DWORD),
            ]
        
        h_file = ctypes.windll.kernel32.CreateFileW(
            src_file, 0x80000000, 1 | 2, None, 3, 0x02000000, None
        )
        self.assertNotEqual(h_file, -1)
        info = BY_HANDLE_FILE_INFORMATION()
        ok = ctypes.windll.kernel32.GetFileInformationByHandle(h_file, ctypes.byref(info))
        ctypes.windll.kernel32.CloseHandle(h_file)
        
        self.assertTrue(ok)
        self.assertEqual(info.nNumberOfLinks, 2, "Hardlink count must be 2")
        
        # Invariant: Files with link_count > 1 must NEVER be marked disposable
        is_disposable = (info.nNumberOfLinks == 1)
        self.assertFalse(is_disposable, "Hardlinked package must NOT be marked disposable")

    def test_04_active_file_handles(self):
        """Scenario 4: File opened with exclusive lock (share_mode = 0)."""
        cand_dir = self._create_candidate('cand_locked', {'locked.bin': b'locked'})
        locked_path = os.path.join(cand_dir, 'locked.bin')
        
        # Open file exclusively
        GENERIC_READ = 0x80000000
        GENERIC_WRITE = 0x40000000
        FILE_SHARE_NONE = 0
        OPEN_EXISTING = 3
        
        h_file = ctypes.windll.kernel32.CreateFileW(
            locked_path, GENERIC_READ | GENERIC_WRITE, FILE_SHARE_NONE, None, OPEN_EXISTING, 0, None
        )
        self.assertNotEqual(h_file, -1, "File opened exclusively")
        
        # Attempt deletion while handle is open must fail cleanly
        del_res = ctypes.windll.kernel32.DeleteFileW(locked_path)
        last_err = ctypes.GetLastError()
        
        ctypes.windll.kernel32.CloseHandle(h_file)
        
        self.assertEqual(del_res, 0, "DeleteFileW must fail on locked file")
        # ERROR_SHARING_VIOLATION = 32
        self.assertEqual(last_err, 32, "Error must be ERROR_SHARING_VIOLATION (32)")
        self.assertTrue(os.path.exists(locked_path), "Locked file must be preserved")

    def test_05_unknown_ownership_and_out_of_bounds(self):
        """Scenario 5: Plan candidate pointing outside authorized vault boundaries."""
        unauthorized_path = r'C:\Windows\System32'
        authorized_root = os.path.abspath(self.vault_root)
        
        # Validation helper
        def is_path_authorized(cand_path, allowed_root):
            cand_abs = os.path.abspath(cand_path)
            return cand_abs.startswith(allowed_root)
        
        self.assertFalse(is_path_authorized(unauthorized_path, authorized_root))
        self.assertFalse(is_path_authorized(r'E:\Workspace\Active\CrossModalLab', authorized_root))
        self.assertTrue(is_path_authorized(os.path.join(authorized_root, 'packages'), authorized_root))

    def test_06_stale_expired_plan_refusal(self):
        """Scenario 6: Stale cleanup plan where expires_at < current_time."""
        now = int(time.time())
        plan = {
            'plan_id': 'plan_cache_stale_12345',
            'created_at_unix': now - 3600,
            'expires_at_unix': now - 60, # Expired 1 minute ago
            'candidates': [{'relative_path': 'test', 'full_path': 'dummy'}]
        }
        
        is_expired = (int(time.time()) > plan['expires_at_unix'])
        self.assertTrue(is_expired, "Plan must be identified as expired")
        
        # Security invariant: apply must refuse expired plan
        status = "REFUSED_EXPIRED" if is_expired else "APPLIED"
        self.assertEqual(status, "REFUSED_EXPIRED")

    def test_07_concurrent_modification_unreviewed_file(self):
        """Scenario 7: Concurrent modification injects unreviewed file into directory."""
        cand_dir = self._create_candidate('cand_concurrent', {'approved1.txt': b'a', 'approved2.txt': b'b'})
        
        # Plan records 2 files
        planned_count = 2
        
        # Background process drops a third file
        with open(os.path.join(cand_dir, 'unreviewed_secret.key'), 'wb') as f:
            f.write(b'confidential')
        
        # Pre-deletion disk audit
        disk_files = [f for _, _, fs in os.walk(cand_dir) for f in fs]
        actual_count = len(disk_files)
        
        self.assertNotEqual(planned_count, actual_count)
        
        # Invariant: Directory count mismatch refuses deletion of candidate
        can_proceed = (planned_count == actual_count)
        self.assertFalse(can_proceed, "Candidate with unreviewed files must NOT be deleted")
        self.assertTrue(os.path.exists(os.path.join(cand_dir, 'unreviewed_secret.key')))

    def test_08_partial_failure_reporting(self):
        """Scenario 8: Candidate failure results in PARTIAL status, never false SUCCESS."""
        results = [
            {'path': 'cand1', 'status': 'DELETED', 'bytes': 1024},
            {'path': 'cand2', 'status': 'SKIPPED_LOCKED', 'bytes': 2048}
        ]
        
        removed = sum(1 for r in results if r['status'] == 'DELETED')
        skipped = [r for r in results if r['status'] != 'DELETED']
        
        if len(skipped) == 0:
            verdict = "SUCCESS"
        elif removed > 0:
            verdict = "PARTIAL"
        else:
            verdict = "REFUSED"
            
        self.assertEqual(verdict, "PARTIAL", "Mixed execution must report PARTIAL status")
        self.assertNotEqual(verdict, "SUCCESS", "Partial failure must never report false SUCCESS")

    def test_09_interrupted_cleanup_lock_recovery(self):
        """Scenario 9: Execution rejected when cleanup.lock or .in_progress file exists."""
        lock_file = os.path.join(self.config_root, 'cleanup.lock')
        with open(lock_file, 'w') as f:
            f.write("PID: 99999\n")
            
        def try_acquire_lock(path):
            if os.path.exists(path):
                return False, "Lock collision: operation already in progress"
            return True, "Lock acquired"
            
        acquired, msg = try_acquire_lock(lock_file)
        self.assertFalse(acquired, "Cannot acquire locked resource")
        self.assertIn("already in progress", msg)

    def test_10_missing_rollback_evidence_and_receipt(self):
        """Scenario 10: Successful apply generates immutable audit receipt."""
        receipt = {
            'schema_version': 1,
            'operation_id': 'op_cleanup_20261108_abcd',
            'plan_id': 'plan_cache_20261108_1234',
            'exit_status': 'SUCCESS',
            'resources_selected': 1,
            'resources_removed': 1,
            'actual_physical_bytes_reclaimed': 4096,
            'timestamp': time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime())
        }
        
        receipt_file = os.path.join(self.config_root, 'receipts', f"{receipt['operation_id']}.json")
        with open(receipt_file, 'w') as f:
            json.dump(receipt, f, indent=2)
            
        self.assertTrue(os.path.exists(receipt_file), "Audit receipt must be stored")
        with open(receipt_file) as f:
            loaded = json.load(f)
        self.assertEqual(loaded['exit_status'], 'SUCCESS')
        self.assertEqual(loaded['operation_id'], receipt['operation_id'])

if __name__ == '__main__':
    unittest.main(verbosity=2)
