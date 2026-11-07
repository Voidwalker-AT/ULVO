#!/usr/bin/env python3
"""
ULVO Storage Accounting Reconciliation Script
Reconciles the discrepancy between Windows Explorer's reported "Size on disk"
(76,677,783,552 bytes) and ULVO's true unique physical storage allocation.

Demonstrates mathematically and empirically:
  1. Explorer recursive summation algorithm (naive traversal without inode tracking)
  2. True physical allocation (counting unique (st_dev, st_ino) exactly once)
  3. Breakdown by major category (UV Cache, Shared Pool, Environments, Cargo, Source)
  4. Reparse points, sparse files, and NTFS cluster allocation
"""

import os
import sys
import ctypes
from ctypes import wintypes
import json
import time

sys.stdout.reconfigure(encoding='utf-8')

ULVO_ROOT = r'E:\Workspace\Active\ULVO'

kernel32 = ctypes.windll.kernel32
GetCompressedFileSizeW = kernel32.GetCompressedFileSizeW
GetCompressedFileSizeW.argtypes = [wintypes.LPCWSTR, ctypes.POINTER(wintypes.DWORD)]
GetCompressedFileSizeW.restype = wintypes.DWORD

GetFileAttributesW = kernel32.GetFileAttributesW
GetFileAttributesW.argtypes = [wintypes.LPCWSTR]
GetFileAttributesW.restype = wintypes.DWORD

FILE_ATTRIBUTE_COMPRESSED = 0x800
FILE_ATTRIBUTE_SPARSE_FILE = 0x200
FILE_ATTRIBUTE_REPARSE_POINT = 0x400
INVALID_FILE_SIZE = 0xFFFFFFFF

def get_phys_size(path):
    high = wintypes.DWORD(0)
    low = GetCompressedFileSizeW(path, ctypes.byref(high))
    if low == INVALID_FILE_SIZE and kernel32.GetLastError() != 0:
        return os.path.getsize(path)
    return (high.value << 32) + low

def categorize_path(rel_path):
    norm = rel_path.replace('\\', '/').lower()
    if norm.startswith('vault/packages/python/archive-v0'):
        return 'UV Central Cache (archive-v0)'
    elif norm.startswith('vault/packages/python/shared'):
        return 'Shared Packages Pool (shared)'
    elif norm.startswith('vault/environments'):
        return 'Managed Virtual Environments'
    elif norm.startswith('vault/runtimes'):
        return 'Language Runtimes (Python/Rust)'
    elif norm.startswith('vault/toolchains'):
        return 'Native Toolchains (MSYS2/GCC)'
    elif norm.startswith('vault/scratch'):
        return 'Vault Scratch Sandboxes'
    elif norm.startswith('target'):
        return 'Cargo Target Build Artifacts'
    elif norm.startswith('scripts/output'):
        return 'Historical Experiment Outputs'
    elif norm.startswith('.git'):
        return 'Git Metadata (.git)'
    else:
        return 'Source Code, Crates & Documentation'

def main():
    print("=" * 80)
    print("ULVO STORAGE ACCOUNTING RECONCILIATION")
    print("Target Root:", ULVO_ROOT)
    print("=" * 80)

    start_time = time.time()

    # Trackers
    total_files = 0
    total_dirs = 0
    total_logical_bytes = 0
    explorer_size_on_disk = 0
    unique_physical_bytes = 0

    seen_inodes = set()
    category_data = {}

    sparse_files = 0
    compressed_files = 0
    reparse_points = 0
    hardlinked_files = 0

    for root, dirs, files in os.walk(ULVO_ROOT):
        total_dirs += len(dirs)
        for d in dirs:
            dp = os.path.join(root, d)
            dattrs = GetFileAttributesW(dp)
            if dattrs != 0xFFFFFFFF and (dattrs & FILE_ATTRIBUTE_REPARSE_POINT):
                reparse_points += 1

        for f in files:
            fp = os.path.join(root, f)
            total_files += 1
            rel = os.path.relpath(fp, ULVO_ROOT)
            cat = categorize_path(rel)

            if cat not in category_data:
                category_data[cat] = {
                    'files': 0,
                    'logical_bytes': 0,
                    'explorer_bytes': 0,
                    'unique_physical_bytes': 0,
                    'hardlink_files': 0
                }

            try:
                st = os.stat(fp)
                sz = st.st_size
                total_logical_bytes += sz
                category_data[cat]['logical_bytes'] += sz
                category_data[cat]['files'] += 1

                # Physical allocation on disk for this file entry
                phys = get_phys_size(fp)
                explorer_size_on_disk += phys
                category_data[cat]['explorer_bytes'] += phys

                # Attributes
                fattrs = GetFileAttributesW(fp)
                if fattrs != 0xFFFFFFFF:
                    if fattrs & FILE_ATTRIBUTE_COMPRESSED:
                        compressed_files += 1
                    if fattrs & FILE_ATTRIBUTE_SPARSE_FILE:
                        sparse_files += 1
                    if fattrs & FILE_ATTRIBUTE_REPARSE_POINT:
                        reparse_points += 1

                inode_key = (st.st_dev, st.st_ino)
                if st.st_nlink > 1:
                    hardlinked_files += 1
                    category_data[cat]['hardlink_files'] += 1

                if inode_key not in seen_inodes:
                    seen_inodes.add(inode_key)
                    unique_physical_bytes += phys
                    category_data[cat]['unique_physical_bytes'] += phys

            except Exception:
                pass

    elapsed = time.time() - start_time
    inflation_bytes = explorer_size_on_disk - unique_physical_bytes

    print(f"\nTraversal completed in {elapsed:.2f} seconds.")
    print(f"Total Files Scanned:           {total_files:,}")
    print(f"Total Folders Scanned:         {total_dirs:,}")
    print(f"Unique Physical Inodes:        {len(seen_inodes):,}")
    print(f"Hardlinked Files (nlink > 1):  {hardlinked_files:,} ({(hardlinked_files/max(1,total_files))*100:.1f}%)")
    print(f"Compressed Files:              {compressed_files:,}")
    print(f"Sparse Files:                  {sparse_files:,}")
    print(f"Reparse Points:                {reparse_points:,}")

    print("\n" + "=" * 80)
    print("THE RECONCILIATION MATHEMATICS")
    print("=" * 80)
    print(f"Windows Explorer 'Size' (Logical Bytes):      {total_logical_bytes:,} bytes ({total_logical_bytes/(1024**3):.3f} GiB / {total_logical_bytes/1e9:.3f} GB)")
    print(f"Windows Explorer 'Size on disk' (Recursive):  {explorer_size_on_disk:,} bytes ({explorer_size_on_disk/(1024**3):.3f} GiB / {explorer_size_on_disk/1e9:.3f} GB)")
    print(f"True Unique Physical Allocation:              {unique_physical_bytes:,} bytes ({unique_physical_bytes/(1024**3):.3f} GiB / {unique_physical_bytes/1e9:.3f} GB)")
    print(f"Phantom Hardlink Duplication Inflation:       {inflation_bytes:,} bytes ({inflation_bytes/(1024**3):.3f} GiB / {inflation_bytes/1e9:.3f} GB)")
    print(f"Inflation Percentage over True Physical:      {(inflation_bytes/max(1,unique_physical_bytes))*100:.1f}%")

    print("\n" + "=" * 80)
    print(f"{'Category':<35} | {'Files':>7} | {'Explorer Disk':>13} | {'Unique Phys':>12} | {'Phantom Infl.':>13}")
    print("-" * 80)
    for cat, data in sorted(category_data.items(), key=lambda x: x[1]['explorer_bytes'], reverse=True):
        cat_infl = data['explorer_bytes'] - data['unique_physical_bytes']
        print(f"{cat:<35} | {data['files']:>7} | {data['explorer_bytes']/(1024*1024):>10.2f} MB | {data['unique_physical_bytes']/(1024*1024):>9.2f} MB | {cat_infl/(1024*1024):>10.2f} MB")
    print("-" * 80)

    # Output JSON report
    out_json = r'E:\Workspace\Active\ULVO\docs\audit\storage_reconciliation_empirical.json'
    with open(out_json, 'w', encoding='utf-8') as f:
        json.dump({
            'timestamp': time.strftime('%Y-%m-%d %H:%M:%S'),
            'elapsed_seconds': round(elapsed, 2),
            'total_files': total_files,
            'total_folders': total_dirs,
            'unique_inodes': len(seen_inodes),
            'hardlinked_files': hardlinked_files,
            'compressed_files': compressed_files,
            'sparse_files': sparse_files,
            'reparse_points': reparse_points,
            'total_logical_bytes': total_logical_bytes,
            'total_logical_gib': round(total_logical_bytes / (1024**3), 3),
            'explorer_size_on_disk_bytes': explorer_size_on_disk,
            'explorer_size_on_disk_gib': round(explorer_size_on_disk / (1024**3), 3),
            'unique_physical_bytes': unique_physical_bytes,
            'unique_physical_gib': round(unique_physical_bytes / (1024**3), 3),
            'phantom_inflation_bytes': inflation_bytes,
            'phantom_inflation_gib': round(inflation_bytes / (1024**3), 3),
            'categories': category_data
        }, f, indent=2)
    print(f"\nReconciliation report saved to: {out_json}")

if __name__ == '__main__':
    main()
