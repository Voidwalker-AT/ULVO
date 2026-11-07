#!/usr/bin/env python3
"""
ULVO Corrected Storage Accounting Engine
Order-independent, cross-category multi-inode attribution and physical allocation measurement.

Metrics:
  1. Logical Size: Sum of uncompressed file lengths (st_size).
  2. Recursive Allocated Size: Explorer folder properties / du style cluster-allocated sum.
  3. Internal Unique Allocation: Inodes deduplicated within the category.
  4. Exclusive Physical Allocation: Inodes appearing ONLY in this category.
  5. Shared Cross-Category Allocation: Inodes shared across multiple categories.
  6. Independently Reclaimable Allocation: Bytes freed if this category were deleted (references in category == st_nlink).
  7. Total Scanned Physical Allocation: Whole-vault unique inode allocation.
"""

import os
import sys
import json
import time
import ctypes
from ctypes import wintypes

sys.stdout.reconfigure(encoding='utf-8')

kernel32 = ctypes.windll.kernel32
GetCompressedFileSizeW = kernel32.GetCompressedFileSizeW
GetCompressedFileSizeW.argtypes = [wintypes.LPCWSTR, ctypes.POINTER(wintypes.DWORD)]
GetCompressedFileSizeW.restype = wintypes.DWORD

def get_compressed_size(path):
    high = wintypes.DWORD(0)
    low = GetCompressedFileSizeW(path, ctypes.byref(high))
    INVALID_FILE_SIZE = 0xFFFFFFFF
    if low == INVALID_FILE_SIZE and ctypes.GetLastError() != 0:
        return os.path.getsize(path)
    return (high.value << 32) + low

def format_bytes(b):
    gib = b / (1024 ** 3)
    gb = b / (1000 ** 3)
    return f"{gib:8.3f} GiB ({gb:8.3f} GB)"

def scan_category(cat_name, cat_root, error_log):
    files = []
    inodes_dict = {} # inode -> count
    
    if not os.path.exists(cat_root):
        return files, inodes_dict

    try:
        for dirpath, dirnames, filenames in os.walk(cat_root):
            # Do not recurse into directory symlinks or junctions to avoid external loops
            pruned_dirs = []
            for d in dirnames:
                full_d = os.path.join(dirpath, d)
                try:
                    if os.path.islink(full_d):
                        continue
                except Exception:
                    continue
                pruned_dirs.append(d)
            dirnames[:] = pruned_dirs

            for fname in filenames:
                fpath = os.path.join(dirpath, fname)
                try:
                    st = os.stat(fpath, follow_symlinks=False)
                    # Skip symlinks/reparse points
                    if os.path.islink(fpath):
                        continue

                    attrs = getattr(st, 'st_file_attributes', 0)
                    is_comp = bool(attrs & 0x800)
                    is_sparse = bool(attrs & 0x200)

                    log_sz = st.st_size
                    if is_comp or is_sparse:
                        alloc_sz = get_compressed_size(fpath)
                    else:
                        alloc_sz = ((log_sz + 4095) // 4096) * 4096 if log_sz > 0 else 0

                    inode_key = (st.st_dev, st.st_ino)
                    nlink = st.st_nlink

                    files.append({
                        "path": fpath,
                        "inode": inode_key,
                        "logical": log_sz,
                        "alloc": alloc_sz,
                        "nlink": nlink
                    })
                    inodes_dict[inode_key] = inodes_dict.get(inode_key, 0) + 1

                except Exception as e:
                    error_log.append({
                        "category": cat_name,
                        "path": fpath,
                        "error": str(e)
                    })
    except Exception as e:
        error_log.append({
            "category": cat_name,
            "path": cat_root,
            "error": f"Walk error: {e}"
        })

    return files, inodes_dict

def run_accounting(base_dir, categories_map):
    t0 = time.time()
    print("==========================================================================================")
    print(" [ULVO] Order-Independent Storage Accounting & Cross-Category Inode Attribution")
    print(f" Target Directory: {base_dir}")
    print("==========================================================================================")

    error_log = []
    cat_files = {}
    cat_inodes = {}
    all_inodes_to_alloc = {}
    all_inodes_to_logical = {}
    all_inodes_to_nlink = {}

    for cat_name, cat_path in categories_map.items():
        print(f" Scanning category '{cat_name}' ({cat_path})...", end='', flush=True)
        t_sub = time.time()
        files, inodes = scan_category(cat_name, cat_path, error_log)
        cat_files[cat_name] = files
        cat_inodes[cat_name] = inodes

        for f in files:
            ino = f["inode"]
            all_inodes_to_alloc[ino] = f["alloc"]
            all_inodes_to_logical[ino] = f["logical"]
            all_inodes_to_nlink[ino] = f["nlink"]

        print(f" done ({len(files):,} files, {time.time() - t_sub:.2f}s)")

    # Cross-category inode membership
    inode_to_cats = {}
    for cat_name, inodes_dict in cat_inodes.items():
        for ino in inodes_dict:
            if ino not in inode_to_cats:
                inode_to_cats[ino] = set()
            inode_to_cats[ino].add(cat_name)

    # Compute category metrics
    results = {}
    for cat_name in categories_map:
        files = cat_files[cat_name]
        inodes_dict = cat_inodes[cat_name]

        logical_sum = sum(f["logical"] for f in files)
        recursive_alloc_sum = sum(f["alloc"] for f in files)

        unique_inodes = set(inodes_dict.keys())
        internal_unique_alloc = sum(all_inodes_to_alloc[ino] for ino in unique_inodes)

        exclusive_inodes = {ino for ino in unique_inodes if len(inode_to_cats[ino]) == 1}
        shared_inodes = {ino for ino in unique_inodes if len(inode_to_cats[ino]) > 1}

        exclusive_alloc = sum(all_inodes_to_alloc[ino] for ino in exclusive_inodes)
        shared_alloc = sum(all_inodes_to_alloc[ino] for ino in shared_inodes)

        reclaimable_inodes = {ino for ino in unique_inodes if inodes_dict[ino] == all_inodes_to_nlink[ino]}
        reclaimable_alloc = sum(all_inodes_to_alloc[ino] for ino in reclaimable_inodes)

        results[cat_name] = {
            "file_count": len(files),
            "unique_inodes_count": len(unique_inodes),
            "logical_bytes": logical_sum,
            "recursive_alloc_bytes": recursive_alloc_sum,
            "internal_unique_alloc_bytes": internal_unique_alloc,
            "exclusive_alloc_bytes": exclusive_alloc,
            "shared_alloc_bytes": shared_alloc,
            "reclaimable_alloc_bytes": reclaimable_alloc,
            "exclusive_inodes_count": len(exclusive_inodes),
            "shared_inodes_count": len(shared_inodes),
            "reclaimable_inodes_count": len(reclaimable_inodes)
        }

    total_unique_inodes = set(all_inodes_to_alloc.keys())
    total_unique_alloc = sum(all_inodes_to_alloc[ino] for ino in total_unique_inodes)
    total_logical = sum(all_inodes_to_logical[ino] for ino in total_unique_inodes)
    total_recursive_alloc = sum(r["recursive_alloc_bytes"] for r in results.values())
    total_files = sum(r["file_count"] for r in results.values())

    elapsed = time.time() - t0

    # Print summary table
    print("\n------------------------------------------------------------------------------------------")
    print(f"{'Category':<22} | {'Files':<7} | {'Recursive (Explorer)':<18} | {'Exclusive (Unique)':<18} | {'Shared Cross-Cat':<18} | {'Reclaimable':<18}")
    print("------------------------------------------------------------------------------------------")
    for cat_name, r in results.items():
        rec_str = f"{r['recursive_alloc_bytes'] / (1024**3):6.2f} GiB"
        excl_str = f"{r['exclusive_alloc_bytes'] / (1024**3):6.2f} GiB"
        shrd_str = f"{r['shared_alloc_bytes'] / (1024**3):6.2f} GiB"
        recl_str = f"{r['reclaimable_alloc_bytes'] / (1024**3):6.2f} GiB"
        print(f"{cat_name:<22} | {r['file_count']:<7,} | {rec_str:<18} | {excl_str:<18} | {shrd_str:<18} | {recl_str:<18}")

    print("------------------------------------------------------------------------------------------")
    print(" Whole-Vault Physical Summary:")
    print(f"   * Total Tracked Files:               {total_files:,}")
    print(f"   * Total Unique Inodes (Files):       {len(total_unique_inodes):,}")
    print(f"   * Total Logical Size:                {format_bytes(total_logical)}")
    print(f"   * Explorer Recursive Allocated Size: {format_bytes(total_recursive_alloc)}")
    print(f"   * True Unique Physical Allocation:   {format_bytes(total_unique_alloc)}")
    print(f"   * Physical Storage Efficiency Ratio: {total_logical / total_unique_alloc:.2f}x (Logical / Unique Physical)")
    print(f"   * Traversal Inspection Errors:       {len(error_log)}")
    print(f"   * Scan Elapsed Time:                 {elapsed:.2f} seconds")
    print("==========================================================================================")

    output_data = {
        "timestamp": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "base_dir": base_dir,
        "elapsed_seconds": elapsed,
        "summary": {
            "total_files": total_files,
            "total_unique_inodes": len(total_unique_inodes),
            "total_logical_bytes": total_logical,
            "total_recursive_alloc_bytes": total_recursive_alloc,
            "total_unique_alloc_bytes": total_unique_alloc,
            "efficiency_ratio": total_logical / total_unique_alloc if total_unique_alloc > 0 else 1.0,
            "error_count": len(error_log)
        },
        "categories": results,
        "errors": error_log[:50] # save first 50 errors if any
    }

    report_path = os.path.join(base_dir, "docs", "audit", "ULVO_STORAGE_ACCOUNTING_AUDIT.json")
    try:
        os.makedirs(os.path.dirname(report_path), exist_ok=True)
        with open(report_path, "w", encoding="utf-8") as f:
            json.dump(output_data, f, indent=2)
        print(f"[REPORT] Audit data successfully exported to {report_path}")
    except Exception as e:
        print(f"[WARN] Failed to write audit report JSON: {e}")

    return 0

def main():
    base_dir = r"E:\Workspace\Active\ULVO"
    vault_dir = os.path.join(base_dir, "vault")

    categories = {
        "vault_environments": os.path.join(vault_dir, "environments"),
        "vault_packages":     os.path.join(vault_dir, "packages"),
        "vault_registry":     os.path.join(vault_dir, "registry"),
        "vault_runtimes":     os.path.join(vault_dir, "runtimes"),
        "vault_toolchains":   os.path.join(vault_dir, "toolchains"),
        "vault_scratch":      os.path.join(vault_dir, "scratch"),
        "vault_bin_config":   os.path.join(vault_dir, "bin"),
        "repo_target":        os.path.join(base_dir, "target"),
        "repo_src_docs_bin":  os.path.join(base_dir, "src"),
        "repo_scripts":       os.path.join(base_dir, "scripts"),
        "repo_docs":          os.path.join(base_dir, "docs"),
        "repo_git":           os.path.join(base_dir, ".git")
    }

    return run_accounting(base_dir, categories)

if __name__ == '__main__':
    sys.exit(main())
