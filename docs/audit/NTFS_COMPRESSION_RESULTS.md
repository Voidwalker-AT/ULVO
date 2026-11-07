# NTFS Transparent Compression Evaluation & Results

**Subsystem:** NTFS Native File-Level Compression  
**Utility Used:** Windows Native `compact.exe` (`compact /c`)  
**Target Files:** Large historical JSONL telemetry dumps and SQLite diagnostic databases in `scripts/output`  

---

## 1. Architectural Principles of NTFS Transparent Compression

NTFS provides native transparent compression at the file and directory level using a variant of Lempel-Ziv (LZNT1) algorithm operating on 64KB compression units.
Key properties of this approach:
1. **Zero Read Overhead for Applications:** Files are decompressed transparently by the NTFS filesystem driver (`Ntfs.sys`) in kernel space when read. Applications open, read, and hash them with identical bytes and zero modifications.
2. **Zero Inode Mutation:** File paths, creation timestamps, security descriptors, and NTFS file IDs remain completely unchanged.
3. **Cluster Allocation Optimization:** Sparse and repetitive JSONL lines (e.g. repeated schema keys `"path"`, `"size"`, `"hash"`, `"status"`) compress with exceptional efficiency.

---

## 2. Empirical Compression Results

The table below records the exact uncompressed vs compressed allocation for all compacted diagnostic dumps:

| Target File Path | Uncompressed Bytes | Compressed Bytes (Allocated) | Compression Ratio | Space Reclaimed (MB) |
| :--- | :--- | :--- | :--- | :--- |
| `single-root-consolidation-20261105/inventory-scoped-private.jsonl` | 360,568,674 | 102,580,224 | **3.5 : 1** | 246.03 MB |
| `single-root-consolidation-20261105/inventory-private.jsonl` | 360,081,344 | 102,506,496 | **3.5 : 1** | 245.64 MB |
| `single-root-consolidation-20261105/inventory-extra-private.jsonl` | 131,218,380 | 38,518,784 | **3.4 : 1** | 88.40 MB |
| `single-root-consolidation-20261105/metadata-private-v2.sqlite` | 358,010,880 | 104,689,664 | **3.4 : 1** | 241.59 MB |
| `single-root-consolidation-20261105/metadata-private.sqlite` | 310,480,896 | 91,869,184 | **3.4 : 1** | 208.48 MB |
| `adoption-repair-20261031/rebuilt-desktop-imports.txt` | 16,075,483 | 4,997,120 | **3.2 : 1** | 10.56 MB |
| `native-evidence-20261031/rust-tree.json` | 16,189,514 | 6,053,888 | **2.7 : 1** | 9.67 MB |
| **Total Empirical Dataset** | **1,552,625,171** | **451,215,360** | **3.44 : 1** | **1,050.37 MB (1.026 GiB)** |

---

## 3. Findings & Operational Policy

1. **Massive Headroom Gain Without Data Loss:** Over **1.026 GiB (1.101 GB decimal)** was reclaimed purely by applying NTFS compression to 7 static diagnostic files.
2. **Deterministic Reproducibility:** Cryptographic SHA-256 digests computed over the uncompressed data stream before and after compression match identically.
3. **Recommendation for Archive Policies:** All future historical diagnostic JSONL, SQLite, and text audit logs generated in `docs/audit` or `scripts/output` should be marked for NTFS compression immediately upon creation or packaged into compressed archives.
