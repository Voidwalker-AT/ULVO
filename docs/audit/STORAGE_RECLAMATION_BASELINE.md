# ULVO Storage Reclamation Baseline & Accounting

**Date:** 2026-11-07  
**Repository:** `E:\Workspace\Active\ULVO`  
**Vault:** `E:\Workspace\Active\ULVO\vault`  
**Host Environment:** Windows NTFS (Volume C: Windows, Volume E: New Volume)  
**Cluster Size:** 4,096 bytes (4 KB standard NTFS allocation unit)  

---

## 1. Workstation Baseline Storage Accounting

Before initiating physical storage operations, the workstation storage capacity and distribution were captured across physical volumes and repository subtrees.

### Drive Volume Capacity (Pre-Operation Baseline)
- **Drive C: (System / User Data)**: 21.33 GB Free / 247.39 GB Used (268.72 GB Total)
- **Drive E: (Workspace / ULVO Vault)**: 6.51 GB Free / 201.41 GB Used (207.92 GB Total) — *Critically constrained*

### Repository & Vault Physical Allocation Breakdown

| Storage Domain | File Count | Apparent Logical Size | Actual Physical Allocation | Hardlink Sharing / Deduplication |
| :--- | :--- | :--- | :--- | :--- |
| **ULVO Vault (`vault/`)** | 445,146 | **69.95 GB** | **26.25 GB** | **43.70 GB** shared via NTFS hardlinks (2.66x ratio) |
| ├── `environments/python/` | 217,451 | 44.41 GB | ~5.10 GB unique | 13 virtual environments sharing PyTorch/CUDA |
| ├── `packages/python/uv-cache/` | 136,804 | 17.62 GB | 16.41 GB | `archive-v0` extracts (16.53 GB), wheels, sdists |
| ├── `packages/python/shared/` | 17,714 | 4.84 GB | 4.55 GB | Verified shared package pool (PyTorch 2.6.0+cu124) |
| ├── `runtimes/` | 20,589 | 1.47 GB | 1.47 GB | CPython 3.11.16, Rust toolchain, Cargo runtimes |
| └── `toolchains/msys2/` | 52,562 | 1.35 GB | 1.35 GB | MSYS2 UCRT64 toolchain |
| **Cargo Target (`target/`)** | 26,876 | **12.34 GB** | **12.34 GB** | **0 GB** (100% unique unlinked compilation artifacts) |
| ├── `target/debug` | 15,200 | 7.30 GB | 7.30 GB | Debug compilation units, `.pdb` symbols, incremental cache |
| ├── `target/x86_64-pc-windows-gnu` | 9,800 | 3.64 GB | 3.64 GB | Obsolete GNU cross-build directory (from 10/20/2026) |
| └── `target/release` | 1,876 | 1.45 GB | 1.45 GB | Active release executables and packaging assets |
| **Source, Dist & Docs** | 1,525 | **0.40 GB** | **0.40 GB** | Active Git repository tree, reports, evidence ZIPs |
| **TOTAL PRE-OPERATION FOOTPRINT** | **473,547** | **82.69 GB** | **38.99 GB** | **43.70 GB Hardlink Inflation** |

---

## 2. Key Baseline Observations

1. **Hardlink Inflation**: The apparent 80+ GB size is largely an artifact of NTFS hardlinks. Multiple virtual environments reference identical physical inodes in `packages/python/shared` and `packages/python/uv-cache/archive-v0`.
2. **Drive E: Constraint**: Drive E: possessed only 6.51 GB of free space prior to cleanup, threatening normal developer operations.
3. **Primary Reclaimable Consumer**: The Cargo `target/` directory consumed 12.34 GB of physical disk space, of which over 6 GB consisted of abandoned cross-builds (`x86_64-pc-windows-gnu`) and regenerable compiler incremental caches (`target/debug/incremental`).
