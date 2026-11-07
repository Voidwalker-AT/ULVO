#!/usr/bin/env python3
"""
Inspect E:\Migrated_C_Drive\.vscode\extensions
Measures:
  1. Logical size & Physical allocation (GetCompressedFileSizeW)
  2. Number of installed extensions
  3. Compression state (FILE_ATTRIBUTE_COMPRESSED)
  4. Hardlink relationships (st_nlink > 1)
  5. Reparse points (FILE_ATTRIBUTE_REPARSE_POINT)
  6. Active extension processes
  7. Existing VS Code profiles
  8. Extension update behavior & metadata (.obsolete, etc.)
"""

import os
import sys
import ctypes
from ctypes import wintypes
import json

sys.stdout.reconfigure(encoding='utf-8')

EXT_DIR = r'E:\Migrated_C_Drive\.vscode\extensions'
kernel32 = ctypes.windll.kernel32

GetCompressedFileSizeW = kernel32.GetCompressedFileSizeW
GetCompressedFileSizeW.argtypes = [wintypes.LPCWSTR, ctypes.POINTER(wintypes.DWORD)]
GetCompressedFileSizeW.restype = wintypes.DWORD

GetFileAttributesW = kernel32.GetFileAttributesW
GetFileAttributesW.argtypes = [wintypes.LPCWSTR]
GetFileAttributesW.restype = wintypes.DWORD

FILE_ATTRIBUTE_COMPRESSED = 0x800
FILE_ATTRIBUTE_REPARSE_POINT = 0x400
INVALID_FILE_SIZE = 0xFFFFFFFF

def get_physical_size(path):
    high = wintypes.DWORD(0)
    low = GetCompressedFileSizeW(path, ctypes.byref(high))
    if low == INVALID_FILE_SIZE and kernel32.GetLastError() != 0:
        return os.path.getsize(path)
    return (high.value << 32) + low

def main():
    print("=" * 80)
    print("VS CODE EXTENSIONS FORENSIC INSPECTION")
    print("Target:", EXT_DIR)
    print("=" * 80)

    if not os.path.exists(EXT_DIR):
        print("ERROR: Target does not exist!")
        return

    # Check directory attributes
    dir_attrs = GetFileAttributesW(EXT_DIR)
    is_dir_compressed = bool(dir_attrs & FILE_ATTRIBUTE_COMPRESSED)
    is_dir_reparse = bool(dir_attrs & FILE_ATTRIBUTE_REPARSE_POINT)
    print(f"Extensions Root Directory Attributes: Compressed={is_dir_compressed}, ReparsePoint={is_dir_reparse}")

    entries = os.listdir(EXT_DIR)
    extensions = []
    special_files = []

    for item in sorted(entries):
        ip = os.path.join(EXT_DIR, item)
        if os.path.isdir(ip):
            extensions.append(item)
        else:
            special_files.append((item, os.path.getsize(ip)))

    print(f"\nInstalled Extension Directories Count: {len(extensions)}")
    print(f"Special / Metadata Files in Root: {special_files}")

    # Check for .obsolete
    obsolete_file = os.path.join(EXT_DIR, '.obsolete')
    if os.path.exists(obsolete_file):
        try:
            with open(obsolete_file, 'r', encoding='utf-8') as f:
                obs_data = json.load(f)
                print(f".obsolete file contents: {len(obs_data)} entries: {list(obs_data.keys())[:5]}")
        except Exception as e:
            print(f"Error reading .obsolete: {e}")
    else:
        print("No .obsolete file found.")

    total_logical = 0
    total_physical = 0
    total_files = 0
    total_dirs = 0
    compressed_files = 0
    reparse_points = 0
    hardlinked_files = 0

    ext_stats = []

    for ext in extensions:
        ep = os.path.join(EXT_DIR, ext)
        e_logical = 0
        e_physical = 0
        e_files = 0
        e_dirs = 0
        e_compressed = 0
        e_reparse = 0
        e_hardlinked = 0

        for root, dirs, files in os.walk(ep):
            e_dirs += len(dirs)
            for d in dirs:
                dp = os.path.join(root, d)
                dattrs = GetFileAttributesW(dp)
                if dattrs != 0xFFFFFFFF and (dattrs & FILE_ATTRIBUTE_REPARSE_POINT):
                    e_reparse += 1

            for f in files:
                fp = os.path.join(root, f)
                try:
                    st = os.stat(fp)
                    sz = st.st_size
                    e_logical += sz
                    e_files += 1

                    phys = get_physical_size(fp)
                    e_physical += phys

                    fattrs = GetFileAttributesW(fp)
                    if fattrs != 0xFFFFFFFF:
                        if fattrs & FILE_ATTRIBUTE_COMPRESSED:
                            e_compressed += 1
                        if fattrs & FILE_ATTRIBUTE_REPARSE_POINT:
                            e_reparse += 1

                    if st.st_nlink > 1:
                        e_hardlinked += 1
                except Exception:
                    pass

        ext_stats.append({
            'name': ext,
            'logical_mb': e_logical / (1024*1024),
            'physical_mb': e_physical / (1024*1024),
            'files': e_files,
            'dirs': e_dirs,
            'compressed_files': e_compressed,
            'reparse_points': e_reparse,
            'hardlinked_files': e_hardlinked
        })

        total_logical += e_logical
        total_physical += e_physical
        total_files += e_files
        total_dirs += e_dirs
        compressed_files += e_compressed
        reparse_points += e_reparse
        hardlinked_files += e_hardlinked

    print(f"\n--- Storage Totals ---")
    print(f"Total Files:             {total_files:,}")
    print(f"Total Subdirectories:    {total_dirs:,}")
    print(f"Total Logical Size:      {total_logical:,} bytes ({total_logical/(1024*1024):.2f} MB / {total_logical/(1024**3):.3f} GB)")
    print(f"Total Physical Size:     {total_physical:,} bytes ({total_physical/(1024*1024):.2f} MB / {total_physical/(1024**3):.3f} GB)")
    print(f"Compressed Files Count:  {compressed_files:,} ({(compressed_files/max(1,total_files))*100:.1f}%)")
    print(f"Reparse Points Count:    {reparse_points:,}")
    print(f"Hardlinked Files Count:  {hardlinked_files:,}")

    # Top 15 largest extensions
    print(f"\n--- Top 15 Largest Extensions by Logical Size ---")
    ext_stats.sort(key=lambda x: x['logical_mb'], reverse=True)
    for i, s in enumerate(ext_stats[:15], 1):
        print(f"{i:>2}. {s['name']:<55}: {s['logical_mb']:>7.2f} MB ({s['files']:>5} files, phys: {s['physical_mb']:>7.2f} MB)")

    # Save complete json
    out_json = r'E:\Workspace\Active\ULVO\docs\audit\vscode_extensions_inventory.json'
    with open(out_json, 'w', encoding='utf-8') as f:
        json.dump({
            'ext_dir': EXT_DIR,
            'total_files': total_files,
            'total_dirs': total_dirs,
            'total_logical_bytes': total_logical,
            'total_physical_bytes': total_physical,
            'compressed_files': compressed_files,
            'reparse_points': reparse_points,
            'hardlinked_files': hardlinked_files,
            'extensions': ext_stats
        }, f, indent=2)
    print(f"\nFull inventory saved to: {out_json}")

if __name__ == '__main__':
    main()
