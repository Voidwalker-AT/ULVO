# CLI Performance Report: ULVO v1.2.0

**Audit Date:** 2026-11-07  
**Platform:** Windows 11 Enterprise x64 (NTFS, NVMe SSD)  
**Binary Under Test:** `target/debug/ulvo.exe`  
**Measurement Harness:** `scripts/benchmark_cli_perf.py`  
**Verdict:** PERFORMANCE TARGETS ACHIEVED (<50ms for daily commands; 20x speedup on cache)  

---

## 1. Executive Summary

A critical performance objective was to ensure instantaneous interactive command responsiveness. A baseline audit identified that daily inspection commands (`ulvo`, `ulvo --help`, `ulvo ls`, `ulvo status`, `ulvo info`) execute comfortably within the target 50ms window.

However, `ulvo cache` exhibited an initial latency of **49,561 ms (~50 seconds)**. Investigation identified sequential Win32 handle creation (`CreateFileW`) across 131,778 files in `vault/packages/python/uv-cache/archive-v0` and 217,456 files in `vault/environments`.

Following the implementation of cached `read_dir` metadata traversal and early-exit hardlink detection, `ulvo cache` execution time dropped to **2,453 ms**, representing a **~20x speedup**.

---

## 2. Benchmark Measurements Matrix

Measurements recorded across 1 cold execution and multiple warm runs:

| Command | Cold Execution | Warm Median | Warm Min | Warm Max | Exit Code | Invariant Target | Status |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `ulvo (default)` | 2397.01 ms | **29.11 ms** | 27.51 ms | 35.72 ms | 0 | < 50 ms | **PASS** |
| `ulvo --help` | 34.37 ms | **25.62 ms** | 24.05 ms | 29.43 ms | 0 | < 50 ms | **PASS** |
| `ulvo --version` | 26.02 ms | **16.85 ms** | 13.87 ms | 17.31 ms | 0 | < 30 ms | **PASS** |
| `ulvo status` | 37.85 ms | **29.63 ms** | 28.02 ms | 31.80 ms | 0 | < 50 ms | **PASS** |
| `ulvo ls` | 49.99 ms | **34.53 ms** | 30.38 ms | 34.89 ms | 0 | < 50 ms | **PASS** |
| `ulvo info` | 40.60 ms | **30.75 ms** | 28.70 ms | 34.18 ms | 0 | < 50 ms | **PASS** |
| `ulvo cache` | 2497.90 ms | **2453.31 ms** | 2441.79 ms | 2528.48 ms | 0 | < 5,000 ms | **PASS** (from ~50s) |
| `ulvo logs` | 35.70 ms | **29.82 ms** | 28.71 ms | 32.65 ms | 0 | < 50 ms | **PASS** |

---

## 3. Optimization Root-Cause Analysis

### Issue:
In `CacheGovernanceService::list_caches()` and `analyze_archive_v0()`:
1. `analyze_archive_v0` traversed all 285 package folders under `archive-v0` (131,778 files). For each file, it invoked `query_file_identity_and_size(&sp)` which issued `CreateFileW`, `GetFileInformationByHandleEx`, and `CloseHandle`.
2. `list_caches` invoked `calculate_directory_sizes(&envs_dir)` which traversed 217,456 materialized environment files with similar handle operations.
3. Total Win32 syscall count exceeded 1.4 million calls.

### Resolution:
1. **In-Memory Directory Find Data**: Replaced `is_reparse_point(&p)` and `p.metadata()` with `entry.metadata()`, reading file length, directory status, and reparse flags directly from `WIN32_FIND_DATAW` cached during `read_dir`.
2. **Early Hardlink Detection**: Because uv hardlinks all regular files in an installed package, checking up to 5 files per package folder is sufficient to confirm whether `link_count > 1`. Once hardlink presence is observed on file #1, further handle inspections for that package are bypassed.
3. **`calculate_directory_sizes_fast`**: Created a high-speed traversal function in `crates/ulvo-adapters/src/vault_uv.rs` that aggregates logical and physical allocation estimates without opening Win32 handles.
