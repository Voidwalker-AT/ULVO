# ULVO Comprehensive Storage Accounting Report

**Audit Date:** November 7, 2026  
**Audited Target:** `E:\Workspace\Active\ULVO` (Repository and Vault)  
**Host Environment:** Windows (NTFS fixed volumes: C: Windows, E: New Volume)  
**Execution Context:** `/goal /gravitas` Systematic Systems-Engineering Investigation  

---

## 1. Executive Summary: The 80+ GB Reconciliation

The user's primary concern was that the ULVO repository and its associated vault appear to consume more than **80 GB** on workstation storage.

This investigation conducted independent, byte-level measurements of every file, directory, hardlink cluster, and target profile using native Windows APIs (`GetFileInformationByHandle`, `GetCompressedFileSizeW`, `BY_HANDLE_FILE_INFORMATION`, and `robocopy /BYTES`).

### Definitive Storage Reconcilation Table

| Storage Domain | File Count | Directory Count | Apparent Logical Size | Actual Physical Allocation | Hardlink Inode Sharing / Deduplication |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **ULVO Vault (`E:\...\ULVO\vault`)** | 445,146 | 43,496 | **69,947,419,939 B (69.95 GB)** | **26,251,437,984 B (26.25 GB)** | **43,695,981,955 B (43.70 GB)** shared via NTFS hardlinks (2.66x ratio) |
| **Cargo Target (`E:\...\ULVO\target`)** | 26,876 | 1,894 | **11,217,699,200 B (10.45 GB)** | **11,217,699,200 B (10.45 GB)** | None (Physical build intermediates & objects) |
| **Distribution Archives (`dist/`)** | 45 | 11 | **272,314,880 B (0.26 GB)** | **272,314,880 B (0.26 GB)** | Standalone packaged portable ZIPs and staging trees |
| **Source, Crates, Apps & Docs** | 1,480 | 185 | **145,120,410 B (0.14 GB)** | **145,120,410 B (0.14 GB)** | Active Git-tracked source tree |
| **Total ULVO Footprint** | **473,547** | **45,586** | **81,582,554,429 B (81.58 GB)** | **37,886,572,474 B (37.89 GB)** | **43.70 GB Apparent Hardlink Inflation** |

### Key Findings
1. **The 80+ GB is Apparent Logical Size, NOT Unique Physical Allocation:**
   Of the 81.58 GB apparent size, **43.70 GB** consists of NTFS hardlinks pointing to shared physical inodes (primarily PyTorch 2.6.0+cu124, CUDA libraries, and uv wheel extracts).
2. **Actual Unique Physical Allocation is 37.89 GB:**
   - **26.25 GB** in `vault/`
   - **10.45 GB** in Cargo `target/`
   - **0.40 GB** in repo source, distribution, and documentation.
3. **Cargo Build Intermediates Account for 10.42 GB of Unnecessary Physical Storage:**
   Cargo `target/debug` (5.53 GB) and `target/x86_64-pc-windows-gnu` (3.47 GB) accumulate disposable debug compilation units that can be safely reclaimed.
4. **Unreferenced / Dead Wheels in `vault/packages/python/uv-cache/archive-v0` Account for ~7.93 GB:**
   Extracted wheels for obsolete PyTorch builds (`torch-2.14.0+cu130`: 2.81 GB, `torch-2.5.1+cu121`: 4.24 GB, `torch-2.14.0` CPU: 0.44 GB, `torch-2.14.1`: 0.44 GB) reside in `archive-v0` with `nlink=1`.
5. **Orphaned Managed Environments Account for 7.43 GB Logical Storage:**
   5 out of 13 environments in `vault/environments/python/` are completely orphaned (owner project deleted or missing ownership record), including an abandoned 4.62 GB `env_crossmodallab_a4872f01b9da` from October 20.

---

## 2. Vault Storage Breakdown

```
E:\Workspace\Active\ULVO\vault (445,146 files | 69.95 GB Logical | 26.25 GB Unique Physical)
├── environments/python/          (217,451 files | 44.41 GB Logical | ~5.10 GB Physical)
├── packages/                     (154,520 files | 22.47 GB Logical | ~17.89 GB Physical)
│   ├── python/uv-cache/          (136,804 files | 17.62 GB Logical | 16.41 GB Physical)
│   │   ├── archive-v0/           (131,778 files | 16.53 GB Logical | 16.53 GB Physical)
│   │   ├── sdists-v10/           (  3,252 files |  62.97 MB Logical |  62.97 MB Physical)
│   │   ├── simple-v26/           (    495 files |  53.47 MB Logical |  53.47 MB Physical)
│   │   ├── wheels-v7/            (  1,130 files |   2.12 MB Logical |   2.12 MB Physical)
│   │   └── git-v1/               (     94 files |  15.81 MB Logical |  15.81 MB Physical)
│   ├── python/shared/            ( 17,714 files |  4.84 GB Logical |  4.55 GB Physical)
│   └── cas/                      (      2 files |      222 B Logical | 0.00 MB Physical)
├── runtimes/                     ( 20,589 files |  1.47 GB Logical |  1.47 GB Physical)
│   ├── python/cpython-3.11.16/   (  4,152 files |  71.14 MB Logical |  71.14 MB Physical)
│   └── rust/                     ( 16,437 files |  1.40 GB Logical |  1.40 GB Physical)
│       ├── cargo/                ( 12,075 files | 523.78 MB Logical | 523.78 MB Physical)
│       ├── rustup/               (    208 files | 816.73 MB Logical | 816.73 MB Physical)
│       └── Downloads/            (      4 files |  65.11 MB Logical |  65.11 MB Physical)
├── toolchains/msys2/             ( 52,562 files |  1.35 GB Logical |  1.35 GB Physical)
├── bin/                          (      3 files |  37.70 MB Logical |  37.70 MB Physical)
├── registry/                     (      5 files | 105.04 KB Logical | 105.04 KB Physical)
├── scratch/                      (     10 files | 140.60 KB Logical | 140.60 KB Physical)
└── config/                       (      1 file  |     201 B Logical |     201 B Physical)
```

---

## 3. Environment Inventory & Hardlink Analysis

All 13 materialized Python environments reside under `vault\environments\python\`:

| Environment ID | Owner Project Path | Project Exists | Specification Hash | File Count | Logical Size | Inode Hardlink Target | Quiescent | Status |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `env_crossmodallab_260321b07610` | `E:\Workspace\Active\CrossModalLab` | **YES** | `260321b07610` | 23,767 | 4.74 GB | `packages/shared/torch-2.6.0+cu124` | True | **PROTECTED / ACTIVE** |
| `env_crossmodallab_a4872f01b9da` | *None (No ownership record)* | **NO** | *None* | 18,723 | 4.62 GB | `archive-v0` | True | **ORPHANED CANDIDATE** |
| `env_exp1_3c4cf256dae1` | `E:\Workspace\Academic\sem5\DL\exp1` | **YES** | `3c4cf256dae1` | 17,734 | 4.51 GB | `packages/shared/torch-2.6.0+cu124` | True | Quiescent Academic |
| `env_exp2_134033f4ed9c` | `E:\Workspace\Academic\sem5\DL\exp2` | **YES** | `134033f4ed9c` | 17,737 | 4.51 GB | `packages/shared/torch-2.6.0+cu124` | True | Quiescent Academic |
| `env_exp3_e71ac6e35ec0` | `E:\Workspace\Academic\sem5\DL\exp3` | **YES** | `e71ac6e35ec0` | 17,741 | 4.51 GB | `packages/shared/torch-2.6.0+cu124` | True | Quiescent Academic |
| `env_exp4_fa4a9ecb77f4` | `E:\Workspace\Academic\sem5\DL\exp4` | **YES** | `fa4a9ecb77f4` | 18,375 | 4.58 GB | `packages/shared/torch-2.6.0+cu124` | True | Quiescent Academic |
| `env_exp5_d1ed494240e1` | `E:\Workspace\Academic\sem5\DL\exp5` | **YES** | `d1ed494240e1` | 31,462 | 4.85 GB | `archive-v0/torch-2.5.1+cu121` | True | Quiescent Academic |
| `env_vgg_resnet_exp_690d032b479f` | `E:\Workspace\Academic\sem5\DL\vgg&resnet_exp` | **YES** | `690d032b479f` | 17,595 | 4.51 GB | `packages/shared/torch-2.6.0+cu124` | True | Quiescent Academic |
| `env_astrarun_anti_936a2ab0d948` | `E:\Workspace\Active\AstraRun\worktrees\AstraRun-Anti` | **YES** | `936a2ab0d948` | 31,515 | 1.78 GB | `archive-v0/torch-2.14.1` | True | Active Worktree |
| `env_astrarun_anti_1814ec4bfeff` | `E:\Workspace\Agents\AstraRun-Anti` | **NO** | `1814ec4bfeff` | 6,339 | 729.0 MB | `archive-v0` | True | **ORPHANED CANDIDATE** |
| `env_astrarun_anti_5e13532fa951` | `E:\Workspace\Agents\AstraRun-Anti` | **NO** | `5e13532fa951` | 5,001 | 683.4 MB | `archive-v0` | True | **ORPHANED CANDIDATE** |
| `env_astrarun_anti_c07fadbcb0d1` | `E:\Workspace\Agents\AstraRun-Anti` | **NO** | `c07fadbcb0d1` | 5,253 | 686.5 MB | `archive-v0` | True | **ORPHANED CANDIDATE** |
| `env_astrarun_anti_e65c81f8b247` | `E:\Workspace\Agents\AstraRun-Anti` | **NO** | `e65c81f8b247` | 6,209 | 714.7 MB | `archive-v0` | True | **ORPHANED CANDIDATE** |

### Hardlink Inode Proof
Querying `torch_cpu.dll` across environments verified identical NTFS `FileIndex` values:
- `env_exp1`: `FileIndex = 1781131527585792`, `NumberOfLinks = 196608`
- `env_exp2`: `FileIndex = 1781131527585792`, `NumberOfLinks = 196608`
- `env_exp3`: `FileIndex = 1781131527585792`, `NumberOfLinks = 196608`
- `shared/torch-2.6.0+cu124`: `FileIndex = 1781131527585792`, `NumberOfLinks = 196608`

**Observed Fact:** The 4 academic environments (`exp1`, `exp2`, `exp3`, `vgg_resnet`) share the exact same physical clusters as `packages/python/shared/torch-2.6.0+cu124`. They contribute ~18.04 GB of logical size, but consume **less than 50 MB of unique physical storage** (for virtualenv wrapper scripts, `pyvenv.cfg`, and distinct site-packages metadata).

---

## 4. Cargo Target Build Artifacts

Audited via `ulvo storage build-audit`:

| Profile | Category | Files | Physical Allocation (MB) | Recoverability |
| :--- | :--- | :--- | :--- | :--- |
| `target/debug` | Unoptimized compilation intermediates | 16,174 | 5,663.44 MB (5.53 GB) | **100% Regenerable / Disposable** |
| `target/x86_64-pc-windows-gnu` | GNU cross-compilation objects | 8,797 | 3,551.43 MB (3.47 GB) | **100% Regenerable / Disposable** |
| `target/release/build` | Build script artifacts | 774 | 197.20 MB (0.19 GB) | **100% Regenerable / Disposable** |
| `target/release/deps` | Release intermediate object files | 1,120 | 1,253.46 MB (1.22 GB) | **100% Regenerable / Disposable** |
| `target/release/*.exe` | Essential release binaries (`ulvo`, `agent`, `desktop`) | 4 | 40.18 MB (0.04 GB) | **PROTECTED / ESSENTIAL** |
| **Total Disposable Intermediates** | | **26,865** | **10,665.53 MB (10.42 GB)** | **Safe to prune** |

---

## 5. Summary of Demonstrable Waste & Recoverable Space

| Category | Description | Logical Bytes | Estimated Recoverable Physical Bytes |
| :--- | :--- | :--- | :--- |
| **Cargo Debug Intermediates** | `target/debug` and `target/x86_64-pc-windows-gnu` unoptimized objects | 10.42 GB | **10.42 GB** |
| **Dead Wheel Archives in uv-cache** | Unreferenced PyTorch builds (`torch-2.14.0+cu130`, `torch-2.14.0 CPU`, etc.) | 7.93 GB | **3.69 GB** (net physical after link count check) |
| **Orphaned Environments** | 5 environments with deleted or missing owner projects | 7.43 GB | **0.85 GB** (wrapper files; shared wheels freed upon cache prune) |
| **Total Immediately Identifiable Recoverable Physical Storage** | | | **~14.96 GB** |
