import os
import sys
import time

sys.stdout.reconfigure(encoding='utf-8')

ULVO_ROOT = r'E:\Workspace\Active\ULVO'

CATEGORIES = [
    ("Cargo Target", os.path.join(ULVO_ROOT, "target")),
    ("UV Cache (archive-v0)", os.path.join(ULVO_ROOT, "vault", "packages", "python", "uv-cache", "archive-v0")),
    ("UV Cache (wheels/sdists/index)", os.path.join(ULVO_ROOT, "vault", "packages", "python", "uv-cache")),
    ("Shared Packages Pool", os.path.join(ULVO_ROOT, "vault", "packages", "python", "shared")),
    ("CAS Storage", os.path.join(ULVO_ROOT, "vault", "packages", "cas")),
    ("Managed Environments", os.path.join(ULVO_ROOT, "vault", "environments")),
    ("Runtimes (Rust, etc.)", os.path.join(ULVO_ROOT, "vault", "runtimes")),
    ("Toolchains (MSYS2, etc.)", os.path.join(ULVO_ROOT, "vault", "toolchains")),
    ("Scratch Directory", os.path.join(ULVO_ROOT, "vault", "scratch")),
    ("Git Metadata", os.path.join(ULVO_ROOT, ".git")),
    ("Source Code & Documentation", os.path.join(ULVO_ROOT, "crates")),
]

def scan_category(path, global_seen_inodes, exclude_subdirs=None):
    if not os.path.exists(path):
        return 0, 0, 0, 0, 0
        
    logical_bytes = 0
    unique_physical_bytes = 0
    file_count = 0
    hardlinked_files = 0
    single_link_files = 0
    exclude_subdirs = exclude_subdirs or []

    for root, dirs, files in os.walk(path):
        # Exclude subdirs if specified
        if exclude_subdirs:
            dirs[:] = [d for d in dirs if os.path.join(root, d) not in exclude_subdirs]
            
        for f in files:
            fp = os.path.join(root, f)
            try:
                st = os.stat(fp, follow_symlinks=False)
                # Reparse point check
                if hasattr(st, 'st_file_attributes') and (st.st_file_attributes & 0x400):
                    continue
                    
                logical_bytes += st.st_size
                file_count += 1
                
                if st.st_nlink > 1:
                    hardlinked_files += 1
                else:
                    single_link_files += 1
                    
                inode_key = (st.st_dev, st.st_ino)
                if inode_key not in global_seen_inodes:
                    global_seen_inodes.add(inode_key)
                    # Cluster rounding to 4096 bytes
                    alloc = ((st.st_size + 4095) // 4096) * 4096 if st.st_size > 0 else 0
                    unique_physical_bytes += alloc
            except OSError:
                pass
                
    return logical_bytes, unique_physical_bytes, file_count, hardlinked_files, single_link_files

def main():
    print(f"Auditing ULVO Physical Storage Breakdown at {ULVO_ROOT} ...", flush=True)
    t0 = time.perf_counter()
    
    global_seen = set()
    category_results = []
    
    # 1. Target
    res = scan_category(os.path.join(ULVO_ROOT, "target"), global_seen)
    category_results.append(("Cargo Target", res))
    
    # 2. UV Cache archive-v0
    res = scan_category(os.path.join(ULVO_ROOT, "vault", "packages", "python", "uv-cache", "archive-v0"), global_seen)
    category_results.append(("UV Cache (archive-v0)", res))

    # 3. UV Cache other (wheels-v7, sdists, etc. excluding archive-v0)
    archive_dir = os.path.join(ULVO_ROOT, "vault", "packages", "python", "uv-cache", "archive-v0")
    res = scan_category(os.path.join(ULVO_ROOT, "vault", "packages", "python", "uv-cache"), global_seen, exclude_subdirs=[archive_dir])
    category_results.append(("UV Cache (wheels/sdists/index)", res))
    
    # 4. Shared packages
    res = scan_category(os.path.join(ULVO_ROOT, "vault", "packages", "python", "shared"), global_seen)
    category_results.append(("Shared Packages Pool", res))
    
    # 5. CAS
    res = scan_category(os.path.join(ULVO_ROOT, "vault", "packages", "cas"), global_seen)
    category_results.append(("CAS Storage", res))
    
    # 6. Managed environments
    res = scan_category(os.path.join(ULVO_ROOT, "vault", "environments"), global_seen)
    category_results.append(("Managed Environments", res))
    
    # 7. Runtimes
    res = scan_category(os.path.join(ULVO_ROOT, "vault", "runtimes"), global_seen)
    category_results.append(("Runtimes (Rust, etc.)", res))
    
    # 8. Toolchains
    res = scan_category(os.path.join(ULVO_ROOT, "vault", "toolchains"), global_seen)
    category_results.append(("Toolchains (MSYS2, etc.)", res))
    
    # 9. Scratch
    res = scan_category(os.path.join(ULVO_ROOT, "vault", "scratch"), global_seen)
    category_results.append(("Scratch Directory", res))
    
    # 10. Git
    res = scan_category(os.path.join(ULVO_ROOT, ".git"), global_seen)
    category_results.append(("Git Metadata", res))
    
    # 11. Crates & Rest of ULVO
    excluded = [
        os.path.join(ULVO_ROOT, "target"),
        os.path.join(ULVO_ROOT, "vault"),
        os.path.join(ULVO_ROOT, ".git")
    ]
    res = scan_category(ULVO_ROOT, global_seen, exclude_subdirs=excluded)
    category_results.append(("Source, Docs & Scripts", res))

    total_logical = sum(r[0] for _, r in category_results)
    total_physical = sum(r[1] for _, r in category_results)
    total_files = sum(r[2] for _, r in category_results)
    total_hardlinks = sum(r[3] for _, r in category_results)
    total_single = sum(r[4] for _, r in category_results)
    elapsed = time.perf_counter() - t0
    
    print("\n" + "=" * 105)
    print(f"{'Category':<32} | {'Logical (GB)':>12} | {'Physical (GB)':>13} | {'Files':>8} | {'Links >1':>8} | {'Links ==1':>9}")
    print("-" * 105)
    for cat, (log_b, phys_b, fc, hl, sl) in category_results:
        log_gb = log_b / (1024**3)
        phys_gb = phys_b / (1024**3)
        print(f"{cat:<32} | {log_gb:12.2f} | {phys_gb:13.2f} | {fc:8} | {hl:8} | {sl:9}")
    print("-" * 105)
    print(f"{'TOTAL ULVO':<32} | {total_logical / (1024**3):12.2f} | {total_physical / (1024**3):13.2f} | {total_files:8} | {total_hardlinks:8} | {total_single:9}")
    print("=" * 105)
    hardlink_inflation = total_logical - total_physical
    print(f"Hardlink-Inflated Phantom Size: {hardlink_inflation / (1024**3):.2f} GB ({hardlink_inflation / (1024**2):.2f} MB)")
    print(f"Elapsed Time: {elapsed:.2f} seconds across {len(global_seen)} unique NTFS inodes.\n")

if __name__ == "__main__":
    main()
