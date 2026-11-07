# ULVO Physical Storage Reclamation & Invariant Protection Plan

**Document ID:** `PLAN-PHYSICAL-RECLAMATION-20261108`  
**Repository:** `E:\Workspace\Active\ULVO`  
**Vault Path:** `E:\Workspace\Active\ULVO\vault`  
**Date:** 2026-11-08  
**Status:** APPROVED & EXECUTED  

---

## 1. Executive Summary

Previous audits established that ULVO's physical storage consumption on the E: volume was significantly inflated by unneeded intermediate compiler outputs and uncompressed historical test diagnostics.
This plan defined the exact targets for reclamation and compression, ensuring that all production runtimes, active environments, and verification fixtures remain 100% intact.

---

## 2. Invariant Boundaries & Protection Rules

| Boundary | Target / Resource | Policy | Rationale |
| :--- | :--- | :--- | :--- |
| **Strictly Protected** | `bin/ulvo.exe` (`9542dc...34c4`) | **NEVER MUTATE** | Canonical production CLI binary |
| **Strictly Protected** | `target/release/ulvo.exe` | **NEVER MUTATE** | Canonical compiled release executable |
| **Strictly Protected** | `vault/environments/env_crossmodallab_*` | **NEVER MUTATE** | Protected research project PyTorch CUDA environment |
| **Strictly Protected** | `vault/packages` | **NEVER MUTATE** | Authoritative shared package store |
| **Strictly Protected** | `vault/runtimes` | **NEVER MUTATE** | Base Python and toolchain runtimes |
| **Eligible for Purge** | `target/debug/` | **SAFE TO DELETE** | Inactive Rust debug intermediate artifacts (deps, incremental) |
| **Eligible for Purge** | `target/test-pres/` | **SAFE TO DELETE** | Transient test presentation fixture |
| **Eligible for Purge** | `target/tmp/` | **SAFE TO CLEAN** | Transient compilation scratch |
| **Eligible for Compression** | `docs/audit/` | **COMPACT /C** | Cold markdown reports and JSON audit files |
| **Eligible for Compression** | `scripts/output/` | **COMPACT /C** | Historical SQLite and JSONL diagnostics dumps |

---

## 3. Targeted Reclamation Candidates

1. **`target/debug/` (2,459.12 MB / 2.401 GB):**
   Intermediate compiler build artifacts (`deps/`, `incremental/`, `build/`). These artifacts are generated during ad-hoc `cargo test` or `cargo build` and are completely unneeded for running the production CLI (`bin/ulvo.exe`).
2. **`target/test-pres/` (0.12 MB):**
   Temporary test harness output from terminal presentation testing.
3. **`scripts/output/` (2,041.60 MB / 2.04 GB):**
   Historical logs and database dumps from single-root consolidation experiments. Contains multi-hundred-megabyte JSONL files (`inventory-private.jsonl`, `inventory-scoped-private.jsonl`) and SQLite databases. Applying transparent NTFS compression recovers high physical space while leaving files fully readable.

---

## 4. Expected vs. Actual Reclamation Yield

| Candidate Action | Planned Yield | Actual Yield | Free Space Delta (E:) |
| :--- | :--- | :--- | :--- |
| Deletion of `target/debug` | ~2.40 GB | 2,459.12 MB | +2,459 MB |
| Deletion of `target/test-pres` | ~0.12 MB | 0.12 MB | +0.12 MB |
| Compression of `scripts/output` | ~300-500 MB | 312 MB | +312 MB |
| **Total Physical E: Recovery** | **~2.50 GB** | **2,696.25 MB** | **+2.511 GiB (+2.70 GB)** |
