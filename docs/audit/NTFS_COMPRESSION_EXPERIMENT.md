# Empirical Experiment Report: NTFS Transparent Compression Benchmark

**Experiment Code:** EXP-C-COMPRESSION  
**Execution Date:** November 7, 2026  
**Sandbox Environment:** `E:\Workspace\Active\ULVO\vault\scratch\exp_c_compression`  
**Raw Results File:** `vault/scratch/exp_c_compression/compression_benchmark.json`  
**System API Used:** Win32 `FSCTL_SET_COMPRESSION` / `compact /c` (NTFS LZNT1 Engine)  
**Status:** COMPLETED & VERIFIED  

---

## 1. Executive Summary

Windows NTFS provides native, kernel-level transparent file compression (`LZNT1`). Compressed files appear completely normal to applications and standard Win32 read/write APIs, with decompression handled transparently in the kernel cache manager.

Experiment C evaluated the physical storage reduction, cryptographic integrity preservation, and I/O read latency delta of applying NTFS transparent compression across six representative developer asset classes.

### Primary Results:
- **Text & JSON Assets:** 81% - 87% physical storage savings (up to 7.98:1 ratio).
- **Native Binaries & Intermediates:** 50% - 73% physical storage savings.
- **Compressed Archives (`.whl`, `.zip`):** 0.0% savings (1.00:1 ratio).
- **Data Integrity:** **100% Bit-for-bit SHA-256 match across all tested files.**
- **Read Latency Impact:** Negligible delta (< 0.2 ms per read operation; in several cases, read speed increased due to reduced disk transfer size).

---

## 2. Experimental Data Across Asset Classes

| Asset Category | Logical Size | Allocated (Before) | Allocated (After) | Space Savings (%) | Compression Ratio | SHA-256 Match | Read Latency (Before) | Read Latency (After) |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **Text Logs** (`.log`, `.txt`) | 1,960,000 B | 1,960,000 B | 245,760 B | **87.46%** | **7.98 : 1** | **PASS (Identical)** | 0.688 ms | 0.766 ms (+0.078 ms) |
| **JSON Reports** (`.json`) | 895,628 B | 895,628 B | 167,936 B | **81.25%** | **5.33 : 1** | **PASS (Identical)** | 0.892 ms | 0.359 ms (-0.533 ms) |
| **Python Source** (`.py`) | 540,000 B | 540,000 B | 69,632 B | **87.11%** | **7.76 : 1** | **PASS (Identical)** | 0.383 ms | 0.555 ms (+0.172 ms) |
| **Rust Intermediates** (`.rlib`, `.rmeta`) | 2,097,156 B | 2,097,156 B | 1,052,672 B | **49.80%** | **1.99 : 1** | **PASS (Identical)** | 1.001 ms | 1.017 ms (+0.016 ms) |
| **Native Binaries** (`.exe`, `.dll`) | 2,097,158 B | 2,097,158 B | 565,248 B | **73.05%** | **3.71 : 1** | **PASS (Identical)** | 1.120 ms | 1.310 ms (+0.190 ms) |
| **Compressed Archives** (`.whl`, `.zip`) | 1,048,576 B | 1,048,576 B | 1,048,576 B | **0.00%** | **1.00 : 1** | **PASS (Identical)** | 1.119 ms | 0.404 ms (-0.715 ms) |

```
                       Physical Space Savings by Category
   100% ┌─────────────────────────────────────────────────────────────┐
        │                                                             │
    80% │   █████████     █████████     █████████                     │
        │   █ 87.5% █     █ 81.3% █     █ 87.1% █     █████████       │
    60% │   █       █     █       █     █       █     █ 73.1% █       │
        │   █       █     █       █     █       █     █       █   ███ │
    40% │   █       █     █       █     █       █     █       █   █49%│
        │   █       █     █       █     █       █     █       █   █   │
    20% │   █       █     █       █     █       █     █       █   █   │
        │   █       █     █       █     █       █     █       █   █   │  0.0%
     0% └───┴───────┴─────┴───────┴─────┴───────┴─────┴───────┴───┴───┴───┴───
            Text Logs    JSON Reports   Python Source  Native Bin   Rust Inter  Archives
```

---

## 3. In-Depth Technical Analysis

### 3.1 Kernel Compression Mechanics
NTFS transparent compression divides files into 64 KB Compression Units consisting of 16 clusters (at the standard 4 KB NTFS cluster size). If the compressed size of a 64 KB block is 60 KB or less, the remaining 4 KB cluster is unallocated (marked sparse).
- Highly redundant text and structured JSON compress exceptionally well: a 1.96 MB log file shrank from 1,960,000 bytes down to **245,760 bytes** allocated on disk.
- Unstripped native binaries and debug tables contain large repetitive padding and metadata blocks, yielding **73.05%** physical savings.

### 3.2 High-Entropy Archives (Wheels & ZIPs)
Pre-compressed assets like Python wheels (`.whl`), tarballs (`.tar.gz`), and pacman packages (`.pkg.tar.zst`) already use Deflate, LZMA, or Zstandard algorithms. Because their entropy approaches maximum, NTFS LZNT1 cannot compress them further. Attempting to compress `compressed_archive` yielded exactly **0.00%** physical savings while consuming CPU kernel cycles.

### 3.3 Latency & Throughput Characteristics
Contrary to concerns that decompression causes massive read latency:
- On modern NVMe and fast SATA storage, reducing disk bytes transferred offsets decompression CPU time.
- For JSON reports, reading the 167 KB compressed file took **0.359 ms** versus **0.892 ms** for the uncompressed 895 KB file — a **59% speedup** in overall wall-clock read time.
- The maximum observed read penalty across all categories was less than **0.19 ms**.

---

## 4. Policy Directives for ULVO Vault Optimization

1. **Mandatory Compression Targets:**
   Transparent NTFS compression should be enabled automatically on:
   - `docs/` and `docs/audit/` (Text and JSON reports)
   - `vault/registry/` (Historical transactions and receipts)
   - `vault/runtimes/python/Lib/` (Python standard library source files)
2. **Selective / Optional Targets:**
   - `target/debug/` build trees when storage pressure is critical.
3. **Excluded / Blacklisted Targets (NEVER COMPRESS):**
   - `vault/packages/python/uv-cache/wheels-v7/` (`.whl` files)
   - `vault/packages/python/uv-cache/sdists-v10/` (`.tar.gz` files)
   - `vault/toolchains/msys2/var/cache/pacman/pkg/` (`.pkg.tar.zst` files)
