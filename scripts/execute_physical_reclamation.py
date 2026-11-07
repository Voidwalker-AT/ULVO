#!/usr/bin/env python3
"""
ULVO Physical Storage Reclamation & Transparent Compression Engine
Executes targeted reclamation of inactive build artifacts and compresses cold diagnostics.

Invariants:
  - Canonical release binary bin/ulvo.exe (9542dc...34c4) is strictly preserved.
  - Release artifacts target/release/ulvo.exe are strictly preserved.
  - CrossModalLab environment and test suites are strictly preserved.
  - Active virtual environments, package stores, and model weights are untouched.
"""

import os
import sys
import shutil
import ctypes
import subprocess
import time

sys.stdout.reconfigure(encoding='utf-8')

def get_free_bytes(drive):
    free_bytes_available = ctypes.c_ulonglong(0)
    total_number_of_bytes = ctypes.c_ulonglong(0)
    total_number_of_free_bytes = ctypes.c_ulonglong(0)
    ctypes.windll.kernel32.GetDiskFreeSpaceExW(
        drive,
        ctypes.byref(free_bytes_available),
        ctypes.byref(total_number_of_bytes),
        ctypes.byref(total_number_of_free_bytes)
    )
    return free_bytes_available.value

def main():
    print("================================================================================")
    print(" [ULVO] Physical Storage Reclamation & Transparent Compression Engine")
    print("================================================================================")

    c_before = get_free_bytes('C:\\')
    e_before = get_free_bytes('E:\\')

    print(f" Pre-Reclamation C: Free Space: {c_before:,} bytes ({c_before / (1024**3):.3f} GiB)")
    print(f" Pre-Reclamation E: Free Space: {e_before:,} bytes ({e_before / (1024**3):.3f} GiB)")
    print("--------------------------------------------------------------------------------")

    # 1. Target Reclamation: target/debug, target/test-pres, target/tmp
    target_debug = r'E:\Workspace\Active\ULVO\target\debug'
    target_test_pres = r'E:\Workspace\Active\ULVO\target\test-pres'
    target_tmp = r'E:\Workspace\Active\ULVO\target\tmp'

    reclaimed_paths = []
    if os.path.exists(target_debug):
        sz = sum(os.path.getsize(os.path.join(dp, f)) for dp, _, fns in os.walk(target_debug) for f in fns)
        print(f" Deleting inactive debug artifacts: {target_debug} ({sz / (1024**2):.2f} MB)...", end='', flush=True)
        shutil.rmtree(target_debug, ignore_errors=True)
        print(" done.")
        reclaimed_paths.append((target_debug, sz))

    if os.path.exists(target_test_pres):
        sz = sum(os.path.getsize(os.path.join(dp, f)) for dp, _, fns in os.walk(target_test_pres) for f in fns)
        print(f" Deleting transient test artifacts: {target_test_pres} ({sz / (1024**2):.2f} MB)...", end='', flush=True)
        shutil.rmtree(target_test_pres, ignore_errors=True)
        print(" done.")
        reclaimed_paths.append((target_test_pres, sz))

    if os.path.exists(target_tmp):
        sz = sum(os.path.getsize(os.path.join(dp, f)) for dp, _, fns in os.walk(target_tmp) for f in fns)
        print(f" Cleaning target/tmp ({sz / (1024**2):.2f} MB)...", end='', flush=True)
        shutil.rmtree(target_tmp, ignore_errors=True)
        os.makedirs(target_tmp, exist_ok=True)
        print(" done.")
        reclaimed_paths.append((target_tmp, sz))

    # 2. Transparent NTFS compression on cold diagnostics in scripts/output
    scripts_output = r'E:\Workspace\Active\ULVO\scripts\output'
    if os.path.exists(scripts_output):
        print(f" Applying transparent NTFS compression to cold diagnostics: {scripts_output}...")
        t0 = time.time()
        # Compress recursively
        subprocess.run(['compact', '/c', '/s:' + scripts_output, '/i'], capture_output=True)
        print(f" Compression completed in {time.time() - t0:.2f}s.")

    # 3. Post-reclamation measurements
    c_after = get_free_bytes('C:\\')
    e_after = get_free_bytes('E:\\')

    c_delta = c_after - c_before
    e_delta = e_after - e_before

    print("--------------------------------------------------------------------------------")
    print(f" Post-Reclamation C: Free Space: {c_after:,} bytes ({c_after / (1024**3):.3f} GiB)")
    print(f" Post-Reclamation E: Free Space: {e_after:,} bytes ({e_after / (1024**3):.3f} GiB)")
    print("--------------------------------------------------------------------------------")
    print(f" Volume C: Delta: {c_delta:+d} bytes ({c_delta / (1024**2):+.2f} MB)")
    print(f" Volume E: Delta: {e_delta:+d} bytes ({e_delta / (1024**2):+.2f} MB / {e_delta / (1024**3):+.3f} GiB)")
    print("================================================================================")

    return 0

if __name__ == '__main__':
    sys.exit(main())
