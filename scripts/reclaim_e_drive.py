#!/usr/bin/env python3
"""
ULVO E: Drive Forensic Storage Reclamation Engine (Hardened / Non-Destructive Mode)
Historical Reference & Forensic Audit Tool.

SAFETY CORRECTION (2026-11-07):
Destructive timestamp-based Cargo pruning has been permanently disabled in this script.
Cargo artifact validity is governed by dependency graphs, feature flags, and build profiles,
not by file modification timestamps. Pruning older hashes can break multi-profile builds
and invalidate valid cache artifacts.

Supported Cargo cache management practices:
  1. Use isolated, disposable target directories: CARGO_TARGET_DIR=<path> for transient test runs.
  2. Use official Cargo commands: cargo clean --package <name> when a crate requires full rebuild.
  3. Never run blind 'cargo clean' across the entire workspace.
"""

import os
import sys
import shutil
import glob
import subprocess
import stat
import time
import argparse

sys.stdout.reconfigure(encoding='utf-8')

ULVO_ROOT = r'E:\Workspace\Active\ULVO'
E_ROOT = r'E:'

def get_e_free_bytes():
    return shutil.disk_usage(E_ROOT).free

def main():
    parser = argparse.ArgumentParser(description="ULVO E: Drive Forensic Tool (Hardened Non-Destructive Mode)")
    parser.add_argument('--audit-only', action='store_true', default=True,
                        help="Audit build artifact and test fixture allocation without mutations.")
    args = parser.parse_args()

    print("=" * 80)
    print("ULVO E: DRIVE STORAGE GOVERNANCE & RECLAMATION AUDIT")
    print("=" * 80)
    print("SAFETY NOTICE: All destructive timestamp-based Cargo pruning paths have been")
    print("permanently disabled. This utility operates strictly in non-destructive audit mode.")
    print("=" * 80)

    initial_free = get_e_free_bytes()
    print(f"Current E: Free Space: {initial_free:,} bytes ({initial_free/(1024**3):.3f} GiB / {initial_free/1e9:.3f} GB)")

    # 1. Audit Cargo Target Directory without mutations
    target_dir = os.path.join(ULVO_ROOT, 'target')
    if os.path.exists(target_dir):
        t_files = 0
        t_bytes = 0
        for root, dirs, files in os.walk(target_dir):
            for f in files:
                fp = os.path.join(root, f)
                try:
                    t_bytes += os.path.getsize(fp)
                    t_files += 1
                except Exception:
                    pass
        print(f"\nCargo Target Directory Status:")
        print(f"  Path:        {target_dir}")
        print(f"  Total Files: {t_files:,}")
        print(f"  Total Size:  {t_bytes:,} bytes ({t_bytes/(1024*1024):.2f} MB / {t_bytes/(1024**3):.2f} GB)")
        print(f"  Status:      PRESERVED (No automated deletions permitted)")

    # 2. Audit Historical Outputs
    output_dir = os.path.join(ULVO_ROOT, 'scripts', 'output')
    if os.path.exists(output_dir):
        o_files = 0
        o_bytes = 0
        for root, dirs, files in os.walk(output_dir):
            for f in files:
                fp = os.path.join(root, f)
                try:
                    o_bytes += os.path.getsize(fp)
                    o_files += 1
                except Exception:
                    pass
        print(f"\nHistorical Experiment Outputs Status:")
        print(f"  Path:        {output_dir}")
        print(f"  Total Files: {o_files:,}")
        print(f"  Total Size:  {o_bytes:,} bytes ({o_bytes/(1024*1024):.2f} MB / {o_bytes/(1024**3):.2f} GB)")
        print(f"  Status:      PRESERVED (Forensic records and reports intact)")

    print("\n" + "=" * 80)
    print("AUDIT SUMMARY: Zero mutations performed. All active artifacts preserved.")
    print("=" * 80)

if __name__ == '__main__':
    main()
