# ULVO Storage Reclaimability Correction & 8-Metric Forensic Audit

**Date:** 2026-11-08  
**Repository:** `E:\Workspace\Active\ULVO`  
**Branch:** `codex/native-ecosystem-cache-routing-reliability`  
**Scope:** Order-independent NTFS cluster accounting, hardlink deduplication analysis, and the 8 formal storage metrics.

---

## 1. Executive Summary & Forensic Resolution

Previous storage audit reports produced significant confusion by conflating different storage dimensions:
- Windows Explorer Folder Properties reported ~74–77 GB and ~460k files for `E:\Workspace\Active\ULVO`.
- Some reports incorrectly claimed "16 GB of reclaimable storage" by counting the `uv` cache as disposable, ignoring that deleting it would break offline installations and wipe out protected package stores.
- Naive disk analyzers repeatedly double-counted NTFS hardlinks shared between `vault/packages` and active virtual environments.

A complete empirical scan of the entire ULVO development tree (`E:\Workspace\Active\ULVO`, including vault and repository tree) using `scripts/correct_ulvo_storage_accounting.py` established the ground truth:

```
Total Tracked Files:                         468,918
Total Unique Inodes (Physical Files):        279,148
1. Logical Length (uncompressed st_size):    31.701 GiB ( 34.039 GB)
2. Recursive Length (Explorer / du sum):     73.551 GiB ( 78.975 GB)
3. Unique Physical Allocation (cluster dedup): 31.048 GiB ( 33.337 GB)
4. Hardlink-Shared Allocation (nlink > 1):   12.909 GiB ( 13.861 GB)
5. Physically Exclusive Allocation:          18.060 GiB ( 19.391 GB)
6. Regenerable Storage:                      22.588 GiB ( 24.254 GB)
7. Verified Disposable Storage:               5.733 GiB (  6.156 GB)
8. Approved Reclaimable Storage:              0.000 GiB (  0.000 GB) [NO CLEANUP AUTHORIZED]
```

---

## 2. The 8 Formal Storage Metrics Defined

To prevent misleading claims in future milestones, ULVO enforces 8 distinct, mathematically grounded storage metrics:

### Metric 1: Logical Length (`logical_length`) — 31.701 GiB
The arithmetic sum of file byte lengths (`st_size`), representing the uncompressed size if every file were read sequentially.

### Metric 2: Recursive Length (`recursive_length`) — 73.551 GiB
The sum of cluster-allocated sizes across every directory entry without inode deduplication (the figure displayed by Windows Explorer Properties or naive `du -s`). This reflects the apparent size resulting from multiple hardlinks referencing the same underlying inode.

### Metric 3: Unique Physical Allocation (`unique_physical_allocation`) — 31.048 GiB
The true physical allocation on the NTFS volume, counting each unique filesystem inode `(st_dev, st_ino)` exactly once using its cluster allocation (`GetCompressedFileSizeW`).

### Metric 4: Hardlink-Shared Allocation (`hardlink_shared_allocation`) — 12.909 GiB
The physical allocation of files with `st_nlink > 1`. These files are linked across multiple directory trees (e.g. `vault_environments` and `vault_packages`). Deleting one directory tree does NOT free this physical space; it merely decrements the hardlink reference count.

### Metric 5: Physically Exclusive Allocation (`physically_exclusive_allocation`) — 18.060 GiB
The physical allocation of files with `st_nlink == 1` or whose links are entirely contained within the target category. Deleting this specific category would physically free these clusters to the volume.

### Metric 6: Regenerable Storage (`regenerable_storage`) — 22.588 GiB
Storage that could theoretically be regenerated from canonical remote or build sources (e.g., Cargo `target` binaries and cached `uv` wheel archives). **Critical distinction:** Being regenerable does NOT make a file disposable if it is essential for offline builds or runtime stability.

### Metric 7: Verified Disposable Storage (`verified_disposable_storage`) — 5.733 GiB
Storage that is both regenerable and safe to purge without breaking any runtime environment, toolchain, or offline development capability. Strictly limited to Cargo build outputs (`target/`, 5.73 GiB) and ephemeral scratch fixtures (`vault/scratch`, 0.01 GiB).

### Metric 8: Approved Reclaimable Storage (`approved_reclaimable_storage`) — 0.000 GiB
Storage explicitly approved by the human operator or deployment policy for immediate deletion in the current milestone. In this verification turn, where **no live cleanup is authorized**, this metric is strictly **0.000 GiB**.

---

## 3. Category Breakdown Matrix

| Category | Tracked Files | Recursive Size | Unique Physical | Hardlink Shared | Physical Exclusive | Regenerable | Disposable | Approved |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `vault_environments` | 217,456 | 41.87 GiB | 16.94 GiB | 12.01 GiB | 4.93 GiB | 0.00 GiB | 0.00 GiB | **0.00 GiB** |
| `vault_packages` | 154,520 | 21.29 GiB | 16.86 GiB | 12.02 GiB | 4.85 GiB | 16.86 GiB | 0.00 GiB | **0.00 GiB** |
| `vault_runtimes` | 20,589 | 1.52 GiB | 1.26 GiB | 0.01 GiB | 1.18 GiB | 0.00 GiB | 0.00 GiB | **0.00 GiB** |
| `vault_toolchains` | 52,562 | 1.47 GiB | 1.47 GiB | 0.00 GiB | 1.47 GiB | 0.00 GiB | 0.00 GiB | **0.00 GiB** |
| `vault_registry` | 5 | 0.00 GiB | 0.00 GiB | 0.00 GiB | 0.00 GiB | 0.00 GiB | 0.00 GiB | **0.00 GiB** |
| `vault_bin_config` | 3 | 0.04 GiB | 0.04 GiB | 0.00 GiB | 0.04 GiB | 0.00 GiB | 0.00 GiB | **0.00 GiB** |
| `vault_scratch` | 38 | 0.01 GiB | 0.01 GiB | 0.00 GiB | 0.01 GiB | 0.01 GiB | 0.01 GiB | **0.00 GiB** |
| `repo_target` | 14,725 | 6.60 GiB | 5.73 GiB | 0.88 GiB | 5.73 GiB | 5.73 GiB | 5.73 GiB | **0.00 GiB** |
| `repo_scripts` | 10,765 | 0.75 GiB | 0.75 GiB | 0.00 GiB | 0.75 GiB | 0.00 GiB | 0.00 GiB | **0.00 GiB** |
| `repo_docs` | 340 | 0.00 GiB | 0.00 GiB | 0.00 GiB | 0.00 GiB | 0.00 GiB | 0.00 GiB | **0.00 GiB** |
| `repo_git` | 307 | 0.00 GiB | 0.00 GiB | 0.00 GiB | 0.00 GiB | 0.00 GiB | 0.00 GiB | **0.00 GiB** |
| `repo_src_docs_bin` | 0 | 0.00 GiB | 0.00 GiB | 0.00 GiB | 0.00 GiB | 0.00 GiB | 0.00 GiB | **0.00 GiB** |
| **TOTAL** | **468,918** | **73.551 GiB** | **31.048 GiB** | **12.909 GiB** | **18.060 GiB** | **22.588 GiB** | **5.733 GiB** | **0.000 GiB** |

---

## 4. Volume Free Space Verification

Direct Win32 `GetDiskFreeSpaceExW` measurements confirmed:
- **C: Drive Volume**: **29.122 GiB Free** (268.724 GiB Total)
- **E: Drive Volume**: **23.657 GiB Free** (207.945 GiB Total)
- All historical disk recovery gains on C: and E: remain preserved.
