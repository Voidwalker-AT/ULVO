#!/usr/bin/env python3
"""
Synthetic Fixture Test for Storage Accounting Engine
Proves order-independence, hardlink classification, exclusive vs shared metrics,
and independent reclaimability on known synthetic structures.
"""

import os
import sys
import shutil
import tempfile
import ctypes
from ctypes import wintypes

sys.stdout.reconfigure(encoding='utf-8')

# Win32 API for File ID and Allocation
kernel32 = ctypes.windll.kernel32
GetCompressedFileSizeW = kernel32.GetCompressedFileSizeW
GetCompressedFileSizeW.argtypes = [wintypes.LPCWSTR, ctypes.POINTER(wintypes.DWORD)]
GetCompressedFileSizeW.restype = wintypes.DWORD

def get_file_allocation(path):
    high = wintypes.DWORD(0)
    low = GetCompressedFileSizeW(path, ctypes.byref(high))
    INVALID_FILE_SIZE = 0xFFFFFFFF
    if low == INVALID_FILE_SIZE and ctypes.GetLastError() != 0:
        return os.path.getsize(path)
    return (high.value << 32) + low

def get_file_identity(path):
    st = os.stat(path)
    return (st.st_dev, st.st_ino), st.st_size, st.st_nlink

def analyze_categories(category_paths, traversal_order):
    """
    Performs order-independent multi-category storage accounting.
    """
    # Phase 1: Collect metadata for all entries in all categories independently
    cat_files = {} # cat_name -> list of (relpath, abspath, inode, logical_size, nlink, alloc_size)
    cat_inodes = {} # cat_name -> dict(inode -> count_of_refs)
    all_inodes_to_alloc = {}
    all_inodes_to_logical = {}
    all_inodes_to_nlink = {}
    errors = []

    for cat_name in traversal_order:
        root_dir = category_paths[cat_name]
        cat_files[cat_name] = []
        cat_inodes[cat_name] = {}

        if not os.path.isdir(root_dir):
            continue

        for dirpath, dirnames, filenames in os.walk(root_dir):
            for fname in filenames:
                fpath = os.path.join(dirpath, fname)
                try:
                    inode_key, log_sz, nlink = get_file_identity(fpath)
                    alloc_sz = get_file_allocation(fpath)

                    cat_files[cat_name].append({
                        "path": fpath,
                        "inode": inode_key,
                        "logical": log_sz,
                        "nlink": nlink,
                        "alloc": alloc_sz
                    })

                    cat_inodes[cat_name][inode_key] = cat_inodes[cat_name].get(inode_key, 0) + 1
                    all_inodes_to_alloc[inode_key] = alloc_sz
                    all_inodes_to_logical[inode_key] = log_sz
                    all_inodes_to_nlink[inode_key] = nlink

                except Exception as e:
                    errors.append({"path": fpath, "error": str(e)})

    # Phase 2: Compute global cross-category inode sets
    inode_to_categories = {}
    for cat_name, inodes_dict in cat_inodes.items():
        for inode in inodes_dict:
            if inode not in inode_to_categories:
                inode_to_categories[inode] = set()
            inode_to_categories[inode].add(cat_name)

    # Phase 3: Compute metrics per category
    results = {}
    for cat_name in traversal_order:
        files = cat_files[cat_name]
        inodes_dict = cat_inodes[cat_name]

        logical_sum = sum(f["logical"] for f in files)
        recursive_alloc_sum = sum(f["alloc"] for f in files)

        unique_inodes = set(inodes_dict.keys())
        internal_unique_alloc = sum(all_inodes_to_alloc[ino] for ino in unique_inodes)

        exclusive_inodes = {ino for ino in unique_inodes if len(inode_to_categories[ino]) == 1}
        shared_inodes = {ino for ino in unique_inodes if len(inode_to_categories[ino]) > 1}

        exclusive_alloc = sum(all_inodes_to_alloc[ino] for ino in exclusive_inodes)
        shared_alloc = sum(all_inodes_to_alloc[ino] for ino in shared_inodes)

        # Independently reclaimable: Inodes where the number of references in this category
        # equals the total hardlink count on the volume (st_nlink).
        reclaimable_inodes = {ino for ino in unique_inodes if inodes_dict[ino] == all_inodes_to_nlink[ino]}
        reclaimable_alloc = sum(all_inodes_to_alloc[ino] for ino in reclaimable_inodes)

        results[cat_name] = {
            "file_count": len(files),
            "unique_inodes_count": len(unique_inodes),
            "logical_size": logical_sum,
            "recursive_alloc": recursive_alloc_sum,
            "internal_unique_alloc": internal_unique_alloc,
            "exclusive_alloc": exclusive_alloc,
            "shared_alloc": shared_alloc,
            "reclaimable_alloc": reclaimable_alloc,
            "exclusive_inodes_count": len(exclusive_inodes),
            "shared_inodes_count": len(shared_inodes),
            "reclaimable_inodes_count": len(reclaimable_inodes)
        }

    total_unique_inodes = set(all_inodes_to_alloc.keys())
    total_unique_alloc = sum(all_inodes_to_alloc[ino] for ino in total_unique_inodes)
    total_logical = sum(all_inodes_to_logical[ino] for ino in total_unique_inodes)

    return {
        "categories": results,
        "total_unique_alloc": total_unique_alloc,
        "total_logical": total_logical,
        "errors": errors
    }

def run_synthetic_test():
    temp_dir = tempfile.mkdtemp(prefix="ulvo_synth_test_")
    try:
        cat1_dir = os.path.join(temp_dir, "cat1")
        cat2_dir = os.path.join(temp_dir, "cat2")
        external_dir = os.path.join(temp_dir, "external")
        os.makedirs(cat1_dir)
        os.makedirs(cat2_dir)
        os.makedirs(external_dir)

        # File 1: Exclusive to Cat1 (1000 bytes)
        f1 = os.path.join(cat1_dir, "f1_exclusive.bin")
        with open(f1, "wb") as f:
            f.write(b"A" * 1024)

        # File 2: Shared between Cat1 and Cat2 via hardlink (2048 bytes)
        f2_cat1 = os.path.join(cat1_dir, "f2_shared.bin")
        with open(f2_cat1, "wb") as f:
            f.write(b"B" * 2048)
        f2_cat2 = os.path.join(cat2_dir, "f2_shared_link.bin")
        os.link(f2_cat1, f2_cat2)

        # File 3: Exclusive to Cat2 (4096 bytes)
        f3 = os.path.join(cat2_dir, "f3_exclusive.bin")
        with open(f3, "wb") as f:
            f.write(b"C" * 4096)

        # File 4: Cat2 has a hardlink to external file (8192 bytes)
        f4_ext = os.path.join(external_dir, "f4_external.bin")
        with open(f4_ext, "wb") as f:
            f.write(b"D" * 8192)
        f4_cat2 = os.path.join(cat2_dir, "f4_link_to_external.bin")
        os.link(f4_ext, f4_cat2)

        categories = {"cat1": cat1_dir, "cat2": cat2_dir}

        # Run 1: Order [cat1, cat2]
        res_forward = analyze_categories(categories, ["cat1", "cat2"])

        # Run 2: Order [cat2, cat1]
        res_reverse = analyze_categories(categories, ["cat2", "cat1"])

        print("[TEST] Validating Order-Independence:")
        for metric in ["logical_size", "recursive_alloc", "internal_unique_alloc",
                       "exclusive_alloc", "shared_alloc", "reclaimable_alloc"]:
            c1_fwd = res_forward["categories"]["cat1"][metric]
            c1_rev = res_reverse["categories"]["cat1"][metric]
            c2_fwd = res_forward["categories"]["cat2"][metric]
            c2_rev = res_reverse["categories"]["cat2"][metric]
            assert c1_fwd == c1_rev, f"Order mismatch in Cat1 {metric}: {c1_fwd} != {c1_rev}"
            assert c2_fwd == c2_rev, f"Order mismatch in Cat2 {metric}: {c2_fwd} != {c2_rev}"
            print(f"  * Metric '{metric}' identical across traversal orders (Cat1: {c1_fwd}, Cat2: {c2_fwd})")

        print("\n[TEST] Validating Exclusive vs Shared Allocation:")
        assert res_forward["categories"]["cat1"]["shared_alloc"] > 0, "Cat1 should have shared allocation"
        assert res_forward["categories"]["cat2"]["shared_alloc"] > 0, "Cat2 should have shared allocation"
        assert res_forward["categories"]["cat1"]["shared_alloc"] == res_forward["categories"]["cat2"]["shared_alloc"]
        print(f"  * Shared allocation equal in Cat1 and Cat2: {res_forward['categories']['cat1']['shared_alloc']} bytes")

        print("\n[TEST] Validating Independent Reclaimability:")
        # f1 is reclaimable in cat1 (it has no other links)
        # f2 is NOT reclaimable in cat1 (it has a link in cat2)
        # f3 is reclaimable in cat2 (it has no other links)
        # f4 is NOT reclaimable in cat2 (it has a link in external)
        c1_reclaim = res_forward["categories"]["cat1"]["reclaimable_alloc"]
        c2_reclaim = res_forward["categories"]["cat2"]["reclaimable_alloc"]
        c1_f1_alloc = get_file_allocation(f1)
        c2_f3_alloc = get_file_allocation(f3)
        assert c1_reclaim == c1_f1_alloc, f"Cat1 reclaimable ({c1_reclaim}) != f1 alloc ({c1_f1_alloc})"
        assert c2_reclaim == c2_f3_alloc, f"Cat2 reclaimable ({c2_reclaim}) != f3 alloc ({c2_f3_alloc})"
        print(f"  * Cat1 reclaimable correctly excludes shared f2: {c1_reclaim} bytes")
        print(f"  * Cat2 reclaimable correctly excludes shared f2 and external f4: {c2_reclaim} bytes")

        print("\n[SUCCESS] Synthetic storage accounting qualification passed with 100% precision.")
        return 0
    finally:
        shutil.rmtree(temp_dir, ignore_errors=True)

if __name__ == '__main__':
    sys.exit(run_synthetic_test())
