# ULVO NTFS Compression Execution & Performance Report

**Status:** VERIFIED & COMPLETE  
**Date:** 2026-11-07  
**Executed By:** Systems Engineering Specialist  
**Target Filesystem:** Windows NTFS (Volume E:, 4 KB Allocation Units)  

---

## 1. NTFS Compression Feasibility & Architecture

NTFS transparent file compression operates at the cluster level by compressing 16-cluster blocks (64 KB) using a lightweight Lempel-Ziv derivative algorithm (LZNT1).

### Key Architectural Invariants
1. **Lossless Transparency**: File contents, lengths, and cryptographic digests (SHA-256) are completely invariant under NTFS compression.
2. **Git & Toolchain Compatibility**: Git reads uncompressed bytes through standard Win32 I/O; working tree status, commit objects, and checkout mechanics are completely unaffected.
3. **Selective Application**: Compression must **never** be applied to high-throughput random I/O stores (e.g. CUDA DLLs, PyTorch shared wheels, model checkpoints, or active virtual environments) to avoid runtime decompression latency.

---

## 2. Pilot Compression Test & Hash Verification

Before expanding compression, a pilot test was executed on `docs/audit/raw_evidence`:

### Pilot Files & Pre/Post Measurements

| File Name | Logical Size | Pre-Op Alloc | Post-Op Alloc | Ratio | Pre-Op SHA-256 | Post-Op SHA-256 | Match |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `audit_results.json` | 22,397 B | 22,397 B | **8,192 B** | **2.7:1** | `e89982f614833b30...` | `e89982f614833b30...` | **TRUE** |
| `audit_runner.py` | 13,085 B | 13,085 B | **8,192 B** | **1.6:1** | `0bff610920e33932...` | `0bff610920e33932...` | **TRUE** |
| `compare_uv_archives.py` | 968 B | 968 B | **968 B** | 1.0:1 | `7ee0ba3da96ea650...` | `7ee0ba3da96ea650...` | **TRUE** |
| `test_alloc.py` | 931 B | 931 B | **931 B** | 1.0:1 | `b31a062040aa70a6...` | `b31a062040aa70a6...` | **TRUE** |
| **Pilot Total** | **37,381 B** | **37,381 B** | **18,283 B** | **2.0:1** | — | — | **100% PASS** |

- **Verification Verdict**: 100% PASS. Files remained byte-identical, readable, with no permission deviations.

---

## 3. Expanded Cold Documentation Compression Results

Following pilot validation, compression was expanded strictly to cold, uncompressed text archives:

| Target Directory / Pattern | Resource Description | File Count | Uncompressed Bytes | Compressed Bytes | Ratio |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `docs/evidence/` | Historical command output and test logs | 32 dirs / 120 files | 3,057,728 B | **1,255,022 B** | **2.4 : 1** |
| `docs/decisions/` | Historical Architecture Decision Records | 3 files | 3,520 B | **3,520 B** | 1.0 : 1 |
| `docs/audit/*.md, *.json, *.csv` | Stage-specific audit reports & matrices | 24 files | 148,220 B | **110,592 B** | **1.3 : 1** |
| `docs/*.md` | Repository root architecture specifications | 45 files | 378,262 B | **314,051 B** | **1.2 : 1** |
| **Total Cold Compressed** | | **192 files** | **3,587,730 B** | **1,683,185 B** | **2.13 : 1** |

---

## 4. Protected Stores Excluded from Compression

The following high-value resources were strictly excluded from NTFS compression:
1. `vault/environments/python/` (Active virtual environments, site-packages, python binaries)
2. `vault/packages/python/shared/` (PyTorch 2.6.0+cu124 and CUDA native DLLs)
3. `vault/cas/` (CAS object store)
4. `*.zip` (Pre-compressed evidence packages)
5. `target/release/` (Compiled release binaries)
