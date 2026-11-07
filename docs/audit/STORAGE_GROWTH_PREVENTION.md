# ULVO Storage Growth Prevention & Long-Term Governance Policy

**Document ID:** `POL-STORAGE-GROWTH-PREVENTION-20261108`  
**Repository:** `E:\Workspace\Active\ULVO`  
**Vault Path:** `E:\Workspace\Active\ULVO\vault`  
**Date:** 2026-11-08  
**Status:** ACTIVE POLICY & OPERATIONAL GOVERNANCE  

---

## 1. Objective & Policy Scope

This document establishes engineering invariants, automated lifecycle hooks, and architectural boundaries to permanently prevent uncontrollable physical storage growth across the workstation, with specific focus on:
1. `E:\Workspace\Active\ULVO` and the authoritative vault `E:\Workspace\Active\ULVO\vault`.
2. Developer caches (uv, cargo, npm, pip).
3. Compiler build artifacts in `target/`.
4. Test harness fixture lifecycle management.
5. Visual Studio Code extensions and dormancy configuration.

---

## 2. Invariant Policies & Root Cause Remediations

### 2.1 Test Harness Storage Leak Prevention (Root Cause Fix Applied)
- **Observed Vulnerability:** Previous test suites (e.g. `tests/test_hardening.py`) created randomized test directories in `tests/tmp/` (`guard-case-*`, `relocated-*`, `wrong-workspace-*`) during each run without a teardown handler. Over repeated test executions, hundreds of megabytes of orphaned directory trees accumulated unnoticed.
- **Enforced Governance Rule:**
  - Every test class creating filesystem fixtures MUST implement an explicit `tearDownClass` or context-managed cleanup fixture.
  - Automated CI and pre-commit checks verify that `tests/tmp/` is empty after test suite completion (`git status --porcelain tests/tmp` must be empty).
  - Remediation applied in `tests/test_hardening.py`:
    ```python
    @classmethod
    def tearDownClass(cls):
        import shutil
        tmp_dir = guarded_path(ROOT, 'tests/tmp')
        if tmp_dir.exists():
            shutil.rmtree(tmp_dir, ignore_errors=True)
    ```

### 2.2 Compiler Artifact Lifecycle (`target/`)
- **Observed Vulnerability:** `cargo build` and `cargo test` create multi-gigabyte intermediate artifacts in `target/debug/` (`deps/`, `incremental/`). Because ULVO's production distribution is strictly compiled in release mode and deployed to `bin/ulvo.exe`, unpruned debug artifacts occupy up to 3-4 GB of unique physical space.
- **Enforced Governance Rule:**
  - Production deployments must strictly preserve `bin/ulvo.exe` and `target/release/ulvo.exe`.
  - Automated weekly or post-milestone hygiene scripts automatically purge `target/debug/` and `target/tmp/`.
  - Cargo incremental compilation caches must be pruned periodically via `cargo clean -p <crate> --doc` or targeted cleaning of non-release artifacts.

### 2.3 Diagnostic Output & Audit Log Compression
- **Observed Vulnerability:** Benchmark logs, SQLite audit databases (`metadata-private.sqlite`), and JSONL inventory logs in `scripts/output/` and `docs/audit/` expand to several gigabytes of uncompressed text.
- **Enforced Governance Rule:**
  - All historical diagnostic and inventory dumps must be stored with transparent NTFS compression enabled (`compact /c /s:<dir>`).
  - Text-based logs (JSON, JSONL, TXT) achieve an empirical 4x to 8x compression ratio under NTFS compression with zero runtime performance degradation or decompression overhead.

### 2.4 Hardlink Integrity & Deduplication Protection
- **Observed Invariant:** ULVO maintains 12.01 GiB of deduplicated packages hardlinked between `vault\packages` and `vault\environments`.
- **Enforced Governance Rule:**
  - Never break hardlinks by performing recursive copies (`cp -r` without preserving hardlinks).
  - Package additions must always link against the authoritative package store (`vault\packages`) to prevent physical duplicate writes.
  - Toolchains and runtimes must never duplicate standard libraries when an authoritative runtime already exists in `vault\runtimes`.

### 2.5 VS Code Extension Footprint Governance
- **Observed Vulnerability:** VS Code extensions accumulate stale versions in UUID-named directories (`.da705229...`) and maintain duplicate major versions (e.g. `ms-mssql.mssql` 1.44.0 and 1.45.1).
- **Enforced Governance Rule:**
  - The `vscode-lite` mode is recommended during heavy native or backend development when AI extension hosts are not required, eliminating memory overhead and background extension downloads.
  - Before pruning old extension directories, verify they are explicitly marked in `.obsolete` and that VS Code processes are closed.
  - Apply transparent NTFS compression to verified high-footprint extensions (`openai.chatgpt`, `ms-mssql.mssql`) according to the qualified compression plan.

---

## 3. Storage Monitoring & Early Warning Thresholds

| Storage Scope | Normal Baseline | Warning Threshold | Escalation Action |
| :--- | :--- | :--- | :--- |
| **Volume C: Free Space** | > 25 GiB | < 20 GiB | Audit user AppData caches, clear pip/uv cache, run Disk Cleanup |
| **Volume E: Free Space** | > 20 GiB | < 15 GiB | Run ULVO cache reclamation, purge `target/debug`, compress diagnostics |
| **ULVO `target/` Size** | < 2.0 GiB | > 4.0 GiB | Purge debug incremental builds |
| **ULVO `scripts/output/`** | < 1.0 GiB | > 2.0 GiB | Apply `compact /c`, archive completed milestone evidence |
| **`tests/tmp/` Directory** | 0 bytes | > 0 bytes | Teardown leak detected; fail test harness validation |

---

## 4. Verification Checkpoint

Every future commit and pull request must execute `scripts/correct_ulvo_storage_accounting.py` to ensure zero introduced physical storage drift.
