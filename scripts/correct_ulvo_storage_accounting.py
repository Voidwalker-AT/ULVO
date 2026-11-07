#!/usr/bin/env python3
"""
ULVO Corrected Storage Accounting Engine
Order-independent, cross-category multi-inode attribution and physical allocation measurement.

Scope Clarification:
  Scans the entire ULVO development tree (E:\\Workspace\\Active\\ULVO), which includes:
  - Authoritative vault (environments, packages, runtimes, toolchains, registry, bin)
  - Working repository (target build artifacts, source tree, scripts, docs, .git history)
  The reported ~460k files and ~26.78 GiB physical allocation describes the entire ULVO development tree,
  not exclusively the vault.

The 7 Metric Categories:
  1. Logical Bytes: Sum of uncompressed file lengths (st_size).
  2. Recursive Allocated Bytes: Explorer folder properties / du style cluster-allocated sum (un-deduplicated).
  3. Internal Unique Allocation: Inodes deduplicated within the category.
  4. Cross-Category Shared Allocation: Inodes shared across multiple categories.
  5. Links Outside Tree: Inodes with st_nlink > observed references in the scanned tree.
  6. Semantic Reclaimability vs Physical Exclusivity:
     - Physically Exclusive Bytes: References in category == st_nlink (no links outside category).
     - Semantically Disposable Bytes: Non-zero ONLY if category is verified disposable (e.g., target, scratch);
       strictly 0 for protected environments, runtimes, toolchains, packages, registry, and git.
  7. Volume Free-Space Status: Direct Win32 GetDiskFreeSpaceExW metrics for C: and E: volumes.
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

GetDiskFreeSpaceExW = kernel32.GetDiskFreeSpaceExW
GetDiskFreeSpaceExW.argtypes = [
    wintypes.LPCWSTR,
    ctypes.POINTER(ctypes.c_ulonglong),
    ctypes.POINTER(ctypes.c_ulonglong),
    ctypes.POINTER(ctypes.c_ulonglong)
]
GetDiskFreeSpaceExW.restype = wintypes.BOOL

def get_compressed_size(path):
    high = wintypes.DWORD(0)
    low = GetCompressedFileSizeW(path, ctypes.byref(high))
    INVALID_FILE_SIZE = 0xFFFFFFFF
    if low == INVALID_FILE_SIZE and ctypes.GetLastError() != 0:
        return os.path.getsize(path)
    return (high.value << 32) + low

def get_volume_free_space(drive_path):
    free_bytes_available = ctypes.c_ulonglong(0)
    total_number_of_bytes = ctypes.c_ulonglong(0)
    total_number_of_free_bytes = ctypes.c_ulonglong(0)
    ret = GetDiskFreeSpaceExW(
        wintypes.LPCWSTR(drive_path),
        ctypes.byref(free_bytes_available),
        ctypes.byref(total_number_of_bytes),
        ctypes.byref(total_number_of_free_bytes)
    )
    if ret:
        return {
            "free_bytes": free_bytes_available.value,
            "total_bytes": total_number_of_bytes.value,
            "total_free_bytes": total_number_of_free_bytes.value,
            "free_gib": free_bytes_available.value / (1024 ** 3),
            "total_gib": total_number_of_bytes.value / (1024 ** 3)
        }
    return None

def format_bytes(b):
    gib = b / (1024 ** 3)
    gb = b / (1000 ** 3)
    return f"{gib:8.3f} GiB ({gb:8.3f} GB)"

def scan_category(cat_name, cat_root, error_log):
    files = []
    inodes_dict = {} # inode -> count within this category
    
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

def run_accounting(base_dir, categories_config):
    t0 = time.time()
    print("==========================================================================================")
    print(" [ULVO] Order-Independent Storage Accounting & Cross-Category Inode Attribution")
    print(f" Target Scanned Tree: {base_dir} (Entire ULVO development tree, including vault & repo)")
    print("==========================================================================================")

    volume_c = get_volume_free_space(r"C:\\")
    volume_e = get_volume_free_space(r"E:\\")
    if volume_c and volume_e:
        print(f" [VOLUME STATUS] C: Free: {volume_c['free_gib']:.3f} GiB / {volume_c['total_gib']:.3f} GiB")
        print(f" [VOLUME STATUS] E: Free: {volume_e['free_gib']:.3f} GiB / {volume_e['total_gib']:.3f} GiB")
        print("------------------------------------------------------------------------------------------")

    error_log = []
    cat_files = {}
    cat_inodes = {}
    all_inodes_to_alloc = {}
    all_inodes_to_logical = {}
    all_inodes_to_nlink = {}
    tree_inode_occurrences = {}

    for cat_name, cat_meta in categories_config.items():
        cat_path = cat_meta["path"]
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
            tree_inode_occurrences[ino] = tree_inode_occurrences.get(ino, 0) + 1

        print(f" done ({len(files):,} files, {time.time() - t_sub:.2f}s)")

    # Cross-category inode membership
    inode_to_cats = {}
    for cat_name, inodes_dict in cat_inodes.items():
        for ino in inodes_dict:
            if ino not in inode_to_cats:
                inode_to_cats[ino] = set()
            inode_to_cats[ino].add(cat_name)

    # Inodes with external links (links outside the scanned tree)
    external_link_inodes = {
        ino for ino, nlink in all_inodes_to_nlink.items()
        if nlink > tree_inode_occurrences.get(ino, 0)
    }

    # Compute category metrics
    results = {}
    for cat_name, cat_meta in categories_config.items():
        files = cat_files[cat_name]
        inodes_dict = cat_inodes[cat_name]
        is_disposable = cat_meta.get("is_disposable", False)
        role = cat_meta.get("role", "")

        logical_sum = sum(f["logical"] for f in files)
        recursive_alloc_sum = sum(f["alloc"] for f in files)

        unique_inodes = set(inodes_dict.keys())
        internal_unique_alloc = sum(all_inodes_to_alloc[ino] for ino in unique_inodes)

        # Exclusive: inodes only in this category across the scanned tree
        exclusive_inodes = {ino for ino in unique_inodes if len(inode_to_cats[ino]) == 1}
        shared_inodes = {ino for ino in unique_inodes if len(inode_to_cats[ino]) > 1}

        exclusive_alloc = sum(all_inodes_to_alloc[ino] for ino in exclusive_inodes)
        shared_alloc = sum(all_inodes_to_alloc[ino] for ino in shared_inodes)

        # Physically unshared / self-contained: references in this category == st_nlink
        physically_exclusive_inodes = {ino for ino in unique_inodes if inodes_dict[ino] == all_inodes_to_nlink[ino]}
        physically_exclusive_alloc = sum(all_inodes_to_alloc[ino] for ino in physically_exclusive_inodes)

        # Category external links count
        cat_external_inodes = {ino for ino in unique_inodes if ino in external_link_inodes}
        cat_external_alloc = sum(all_inodes_to_alloc[ino] for ino in cat_external_inodes)

        # The 8 Formal Storage Metrics:
        # 1. Logical Length: sum of uncompressed bytes (st_size)
        # 2. Recursive Length: cluster-allocated sum across all file references
        # 3. Unique Physical Allocation: cluster allocation for unique inodes
        # 4. Hardlink Shared Allocation: unique inodes with st_nlink > 1
        # 5. Physically Exclusive Allocation: unique inodes with nlink == count in category
        # 6. Regenerable Storage: deterministically regenerable assets (target, packages cache, scratch)
        # 7. Verified Disposable Storage: safe to remove without breaking workflows (target, scratch)
        # 8. Approved Reclaimable Storage: authorized for deletion by operator (strictly 0 in this milestone)

        hardlink_shared_inodes = {ino for ino in unique_inodes if all_inodes_to_nlink[ino] > 1}
        hardlink_shared_alloc = sum(all_inodes_to_alloc[ino] for ino in hardlink_shared_inodes)

        is_regenerable = cat_meta.get("is_regenerable", False)
        regenerable_alloc = internal_unique_alloc if is_regenerable else 0

        verified_disposable_alloc = physically_exclusive_alloc if is_disposable else 0
        approved_reclaimable_alloc = 0  # Zero live deletion authorized by operator

        results[cat_name] = {
            "role": role,
            "is_disposable": is_disposable,
            "is_regenerable": is_regenerable,
            "file_count": len(files),
            "unique_inodes_count": len(unique_inodes),
            "logical_length": logical_sum,
            "recursive_length": recursive_alloc_sum,
            "unique_physical_allocation": internal_unique_alloc,
            "hardlink_shared_allocation": hardlink_shared_alloc,
            "physically_exclusive_allocation": physically_exclusive_alloc,
            "regenerable_storage": regenerable_alloc,
            "verified_disposable_storage": verified_disposable_alloc,
            "approved_reclaimable_storage": approved_reclaimable_alloc,
            "external_link_inodes_count": len(cat_external_inodes),
            "external_link_alloc_bytes": cat_external_alloc,
            "exclusive_inodes_count": len(exclusive_inodes),
            "shared_inodes_count": len(shared_inodes),
            "physically_exclusive_inodes_count": len(physically_exclusive_inodes),
        }

    total_unique_inodes = set(all_inodes_to_alloc.keys())
    total_unique_alloc = sum(all_inodes_to_alloc[ino] for ino in total_unique_inodes)
    total_logical = sum(all_inodes_to_logical[ino] for ino in total_unique_inodes)
    total_recursive_alloc = sum(r["recursive_length"] for r in results.values())
    total_files = sum(r["file_count"] for r in results.values())
    total_hardlink_shared = sum(all_inodes_to_alloc[ino] for ino in total_unique_inodes if all_inodes_to_nlink[ino] > 1)
    total_physically_exclusive = sum(all_inodes_to_alloc[ino] for ino in total_unique_inodes if all_inodes_to_nlink[ino] == tree_inode_occurrences.get(ino, 0) and tree_inode_occurrences.get(ino, 0) == 1)
    total_regenerable = sum(r["regenerable_storage"] for r in results.values())
    total_verified_disposable = sum(r["verified_disposable_storage"] for r in results.values())
    total_approved_reclaimable = 0  # No live cleanup authorized

    elapsed = time.time() - t0

    # Print summary table
    print("\n---------------------------------------------------------------------------------------------------------------------------------------------")
    print(f"{'Category':<20} | {'Files':<7} | {'Recursive':<12} | {'Unique Phys':<12} | {'Hardlink-Shrd':<13} | {'Phys Excl':<11} | {'Regenerable':<12} | {'Disposable':<11} | {'Approved'}")
    print("---------------------------------------------------------------------------------------------------------------------------------------------")
    for cat_name, r in results.items():
        rec_str = f"{r['recursive_length'] / (1024**3):6.2f} GiB"
        uniq_str = f"{r['unique_physical_allocation'] / (1024**3):6.2f} GiB"
        shrd_str = f"{r['hardlink_shared_allocation'] / (1024**3):6.2f} GiB"
        phys_excl_str = f"{r['physically_exclusive_allocation'] / (1024**3):6.2f} GiB"
        regen_str = f"{r['regenerable_storage'] / (1024**3):6.2f} GiB" if r['is_regenerable'] else "0.00 GiB"
        disp_str = f"{r['verified_disposable_storage'] / (1024**3):6.2f} GiB" if r['is_disposable'] else "0.00 GiB"
        appr_str = "0.00 GiB"
        print(f"{cat_name:<20} | {r['file_count']:<7,} | {rec_str:<12} | {uniq_str:<12} | {shrd_str:<13} | {phys_excl_str:<11} | {regen_str:<12} | {disp_str:<11} | {appr_str}")

    print("---------------------------------------------------------------------------------------------------------------------------------------------")
    print(" ULVO 8-Metric Storage Accounting Summary (Vault + Repository Tree):")
    print(f"   1. Logical Length (uncompressed st_size):      {format_bytes(total_logical)}")
    print(f"   2. Recursive Length (Explorer / du sum):       {format_bytes(total_recursive_alloc)}")
    print(f"   3. Unique Physical Allocation (cluster-dedup): {format_bytes(total_unique_alloc)}")
    print(f"   4. Hardlink-Shared Allocation (nlink > 1):     {format_bytes(total_hardlink_shared)}")
    print(f"   5. Physically Exclusive Allocation (nlink==1): {format_bytes(total_physically_exclusive)}")
    print(f"   6. Regenerable Storage (reproducible assets):  {format_bytes(total_regenerable)}")
    print(f"   7. Verified Disposable Storage (safe cleanup): {format_bytes(total_verified_disposable)}")
    print(f"   8. Approved Reclaimable Storage (authorized):  0.000 GiB (0.000 GB) [NO CLEANUP AUTHORIZED]")
    print(f"   * Physical Storage Efficiency Ratio:           {total_logical / total_unique_alloc:.2f}x (Logical / Unique Physical)")
    print(f"   * Traversal Inspection Errors:                 {len(error_log)}")
    print(f"   * Scan Elapsed Time:                           {elapsed:.2f} seconds")
    print("=================================================================================================================")

    output_data = {
        "timestamp": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "base_dir": base_dir,
        "elapsed_seconds": elapsed,
        "volume_status": {
            "C:": volume_c,
            "E:": volume_e
        },
        "eight_formal_metrics": {
            "1_logical_length_bytes": total_logical,
            "2_recursive_length_bytes": total_recursive_alloc,
            "3_unique_physical_allocation_bytes": total_unique_alloc,
            "4_hardlink_shared_allocation_bytes": total_hardlink_shared,
            "5_physically_exclusive_allocation_bytes": total_physically_exclusive,
            "6_regenerable_storage_bytes": total_regenerable,
            "7_verified_disposable_storage_bytes": total_verified_disposable,
            "8_approved_reclaimable_storage_bytes": total_approved_reclaimable
        },
        "summary": {
            "total_files": total_files,
            "total_unique_inodes": len(total_unique_inodes),
            "total_logical_bytes": total_logical,
            "total_recursive_alloc_bytes": total_recursive_alloc,
            "total_unique_alloc_bytes": total_unique_alloc,
            "total_hardlink_shared_bytes": total_hardlink_shared,
            "total_physically_exclusive_bytes": total_physically_exclusive,
            "total_regenerable_bytes": total_regenerable,
            "total_verified_disposable_bytes": total_verified_disposable,
            "total_approved_reclaimable_bytes": total_approved_reclaimable,
            "external_link_inodes_count": len(external_link_inodes),
            "efficiency_ratio": total_logical / total_unique_alloc if total_unique_alloc > 0 else 1.0,
            "error_count": len(error_log)
        },
        "categories": results,
        "errors": error_log[:50]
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

    categories_config = {
        "vault_environments": {
            "path": os.path.join(vault_dir, "environments"),
            "is_disposable": False,
            "is_regenerable": False,
            "role": "Protected Python/Conda/PyTorch environments (e.g. CrossModalLab)"
        },
        "vault_packages": {
            "path": os.path.join(vault_dir, "packages"),
            "is_disposable": False,
            "is_regenerable": True,
            "role": "Authoritative consolidated package stores (uv, pip, npm, cargo, gems)"
        },
        "vault_registry": {
            "path": os.path.join(vault_dir, "registry"),
            "is_disposable": False,
            "is_regenerable": False,
            "role": "State manifests and system metadata"
        },
        "vault_runtimes": {
            "path": os.path.join(vault_dir, "runtimes"),
            "is_disposable": False,
            "is_regenerable": False,
            "role": "Authoritative SDKs and runtimes (Rust toolchain, Node, Python, Ruby, Go)"
        },
        "vault_toolchains": {
            "path": os.path.join(vault_dir, "toolchains"),
            "is_disposable": False,
            "is_regenerable": False,
            "role": "Native compilers and build toolchains"
        },
        "vault_scratch": {
            "path": os.path.join(vault_dir, "scratch"),
            "is_disposable": True,
            "is_regenerable": True,
            "role": "Ephemeral test scratch fixtures and temporary files"
        },
        "vault_bin_config": {
            "path": os.path.join(vault_dir, "bin"),
            "is_disposable": False,
            "is_regenerable": False,
            "role": "Authoritative CLI executables and launcher scripts"
        },
        "repo_target": {
            "path": os.path.join(base_dir, "target"),
            "is_disposable": True,
            "is_regenerable": True,
            "role": "ULVO Cargo build artifacts (disposable only via controlled, safe tooling)"
        },
        "repo_src_docs_bin": {
            "path": os.path.join(base_dir, "src"),
            "is_disposable": False,
            "is_regenerable": False,
            "role": "Active Rust source code and crates"
        },
        "repo_scripts": {
            "path": os.path.join(base_dir, "scripts"),
            "is_disposable": False,
            "is_regenerable": False,
            "role": "Ecosystem management and verification automation scripts"
        },
        "repo_docs": {
            "path": os.path.join(base_dir, "docs"),
            "is_disposable": False,
            "is_regenerable": False,
            "role": "Audit reports, architecture specifications, and documentation"
        },
        "repo_git": {
            "path": os.path.join(base_dir, ".git"),
            "is_disposable": False,
            "is_regenerable": False,
            "role": "Git version control repository database"
        }
    }

    return run_accounting(base_dir, categories_config)

if __name__ == '__main__':
    sys.exit(main())
