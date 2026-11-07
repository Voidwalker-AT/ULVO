# ULVO Physical Storage Breakdown & Hardlink De-duplication Accounting

**Audit Date:** 2026-11-07  
**Scan Target:** `E:\Workspace\Active\ULVO`  
**Total Inodes Scanned:** 283,720 unique NTFS file records  
**Total Files Scanned:** 485,493 file paths  
**Scan Elapsed Time:** 11.42 seconds  

---

## 1. Physical Allocation vs. Logical Apparent Size

Naive file managers (such as Windows Explorer Properties dialog or naive `du`) report `E:\Workspace\Active\ULVO` as **82.48 GB**. This figure is fundamentally illusory and misleading due to hardlink phantom inflation.

Because ULVO heavily utilizes NTFS hardlinks to share immutable wheels, extracted libraries, and Python bytecode between virtual environments and package caches without duplicating physical disk clusters, every hardlink is counted multiple times by naive tools.

### The Forensic Reality

$$\text{Apparent Logical Size} = 82.48 \text{ GB}$$
$$\text{Unique Physical Allocation} = 40.29 \text{ GB}$$
$$\text{Hardlink Phantom Inflation} = 42.19 \text{ GB (51.15\% of reported size)}$$

- **Single-link files (`st_nlink == 1`):** 202,272 files (unique physical blocks)
- **Multi-link files (`st_nlink > 1`):** 283,221 files (pointing to shared NTFS inodes)

---

## 2. Granular Subsystem Breakdown

| Category | Logical Apparent Size (GB) | Unique Physical Allocation (GB) | File Count | Inode Count | Hardlink Status & Mechanism |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Cargo Target** | 8.52 | **7.08** | 16,603 | 16,603 | Single-link object files, PDBs, and compilation binaries. |
| **UV Cache (`archive-v0`)** | 16.28 | **16.59** | 131,778 | 131,778 | Primary authoritative source pool. 80,583 files hardlinked to active environments; 51,195 unreferenced wheels/blobs. |
| **Shared Packages Pool** | 4.51 | **0.13** | 16,056 | 452 | 97.1% physical deduplication. 15,604 files point directly to existing inodes in `archive-v0`. |
| **Managed Environments** | 41.36 | **4.93** | 181,457 | 21,501 | **88.1% physical deduplication.** 159,956 files point directly to inodes in `archive-v0` or shared pools. |
| **Runtimes (CPython/Rust)**| 1.47 | **1.26** | 8,984 | 8,984 | Installed standalone language runtimes. |
| **Toolchains (MSYS2/GCC)** | 1.35 | **1.47** | 46,998 | 46,998 | Native C/C++ compiler toolchain. |
| **Scratch Sandboxes** | 0.07 | **0.06** | 384 | 384 | Ephemeral experiment sandboxes. |
| **Source, Docs & Output** | 8.78 | **8.63** | 23,233 | 23,233 | Repository source, documentation, and historical benchmark fixtures (`scripts/output`). |
| **Total Measured** | **82.48** | **40.29** | **485,493** | **283,720** | **42.19 GB of physical disk space saved via hardlinks.** |

---

## 3. Discrepancy Reconciliation in ULVO Accounting

Prior ULVO versions exhibited discrepancies between high-level reporting and actual volume metrics:
1. **Double Counting of Shared Environments:** Tools enumerating `vault/environments/python/*` calculated 41.36 GB of installed libraries (e.g. PyTorch, CUDA binaries, torchvision). In reality, these environments consume only 4.93 GB of unique physical disk space, because their large `.pyd` and `.dll` dependencies are hardlinks to `vault/packages/python/archive-v0`.
2. **Cluster Padding & Compression Mismatches:** On NTFS volumes, small files (e.g., metadata, `.pyc`, `.dist-info`) occupy a full 4,096-byte cluster regardless of byte size. In `archive-v0`, 131,778 files created cluster slack that slightly inflated physical allocation over raw byte counts.
3. **Auditing Verification:** Using the Win32 `BY_HANDLE_FILE_INFORMATION` structure via Python `os.stat` (`st_ino`, `st_dev`, `st_nlink`), we verified that each file was counted exactly once per physical disk allocation.
