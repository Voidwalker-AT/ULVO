# ULVO Storage Growth Prevention & Long-Term Governance Policy

**Document ID:** `POL-STORAGE-GROWTH-PREVENTION-20261108`  
**Repository:** `E:\Workspace\Active\ULVO`  
**Vault Path:** `E:\Workspace\Active\ULVO\vault`  
**Date:** 2026-11-08  
**Status:** ACTIVE POLICY & OPERATIONAL GOVERNANCE (v2.0 - Hardened)  

---

## 1. Executive Summary & Governance Scope

Physical storage expansion on development workstations is rarely caused by application source code; rather, it is driven by uncoordinated intermediate compiler artifacts, unindexed package manager download caches, dangling test fixtures, and unmanaged IDE extensions.

This policy defines the workstation-wide governance framework to guarantee sustainable physical storage allocation across **C:** (OS & User AppData) and **E:** (Development Workspace & Vault). It replaces legacy, reactive, and unsafe deletion scripts with a reference-aware, preview-first, and cryptographically verified storage lifecycle.

### Core Governance Invariants:
1. **Zero Unaudited Deletions:** No script or agent may execute unconditional `shutil.rmtree(..., ignore_errors=True)` or `rmdir /s /q`. All cleanup actions require dry-run previews, explicit `--apply` authorization, and process quiescence checks.
2. **Deterministic Reproducibility:** Lockfiles (`uv.lock`, `Cargo.lock`, `package-lock.json`, `pom.xml`, `go.sum`) must be committed. Pruning of caches must never prevent offline environment reactivation for pinned projects.
3. **Hardlink Inode Preservation:** Authoritative packages in `vault\packages` and linked consumer environments in `vault\environments` must never have hardlinks broken into physical copies.
4. **Canonical Binary Inviolability:** Production binaries (`bin\ulvo.exe` SHA-256 `9542dc...34c4` and `target\release\ulvo.exe`) are strictly protected from accidental deletion or modification.
5. **No Compression Concealment:** Transparent NTFS compression must never be executed with `/i` (ignore errors); all compaction operations require bitwise cryptographic verification.

---

## 2. Multi-Ecosystem Development Cache Governance

ULVO operates as the unified governance layer over language-specific package managers without usurping native runtime resolution authority.

| Ecosystem | Toolchain | Authoritative Cache Location | Pruning Mechanism & Policy | TTL / Retention Rule |
| :--- | :--- | :--- | :--- | :--- |
| **Python** | `uv` / `pip` | `vault\packages\python\uv-cache` | `ulvo cache clear --python` / `uv cache prune` | Cached wheels and zip archives unreferenced for > 30 days are purged; built wheel cache retained. |
| **Rust** | `cargo` / `rustup` | `vault\runtimes\rust\cargo` & `~/.cargo/registry` | `cargo cache --autoclean` / `ulvo cache clear --rust` | `.crate` download archives pruned; unpacked source git checkouts retained for pinned offline builds. |
| **Node.js** | `npm` / `pnpm` | `C:\Users\hp\AppData\Local\npm-cache` | `npm cache verify` (reclaims unindexed `_cacache` garbage) | Never delete `content-v2` blindly; verify integrity via npm engine before compaction. |
| **C / C++** | `MSYS2` / `pacman` | `E:\Migrated_C_Drive\msys64\var\cache\pacman\pkg` | `pacman -Sc --noconfirm` | Retain only currently installed package tarballs; remove stale version archives. |
| **JVM** | `Maven` / `Gradle` | `~/.m2/repository`, `~/.gradle/caches` | `ulvo cache clear --java` | Clean transient wrapper zips and `.tmp` downloads; preserve release `.jar` / `.pom` files. |
| **Ruby** | `gem` / `bundler` | `C:\Users\hp\AppData\Local\gem\cache` | `gem cleanup` | Retain active gem versions; remove outdated multi-version `.gem` archives. |
| **Go** | `go` | `C:\Users\hp\go\pkg\mod\cache` | `go clean -modcache` (gated by ULVO plan) | Only prune when module sum verify passes and upstream mirrors are reachable. |
| **.NET** | `dotnet` / `NuGet` | `~/.nuget/packages` | `dotnet nuget locals all --clear` (gated) | Global package cache pruned only upon explicit user request; SDK fallback stores untouched. |

---

## 3. Compiler Build Artifact Lifecycle (`target/`)

### 3.1 Observed Defect in Previous Practice
Historical maintenance scripts scheduled unconditional deletions of `target/debug/` and `target/tmp/` via cron or unreviewed scripts. This caused:
- Disruptions if a background build or debugger session was active.
- Loss of intermediate debug symbols required during active development cycles.
- Potential race conditions if files were held open, generating Windows sharing violations.

### 3.2 Enforced Lifecycle Rules
1. **Preview by Default:** Cleanup tools (such as `scripts/execute_physical_reclamation.py`) must default to a non-destructive dry-run preview, computing candidate sizes and listing candidate paths.
2. **Process Quiescence Precondition:** Prior to executing any physical cleanup in `target/`, the engine must poll the OS process table and assert that no instances of `cargo.exe`, `rustc.exe`, `link.exe`, or `Code.exe` are running.
3. **Reparse Boundary Assertion:** The engine must inspect filesystem attributes and reject execution if any candidate directory is a symlink, reparse point, or junction point leading outside the repository boundary.
4. **Selective Intermediate Pruning:** During routine maintenance, prefer surgical pruning of incremental caches (`target/debug/incremental/` and `target/debug/deps/`) over total tree deletion, retaining built test binaries if recently executed.

---

## 4. Test Harness Storage Governance

### 4.1 Root Cause Remediation
In previous test runs, integration test fixtures in `tests/tmp/` accumulated over 300 MB of orphaned test files across repetitive runs (`guard-case-*`, `relocated-*`).

### 4.2 Mandatory Test Invariants
1. **Explicit Teardown:** Every test fixture creating directories on disk must implement an explicit `tearDown` or `tearDownClass` handler:
   ```python
   @classmethod
   def tearDownClass(cls):
       import shutil
       tmp_dir = guarded_path(ROOT, 'tests/tmp')
       if tmp_dir.exists():
           shutil.rmtree(tmp_dir, ignore_errors=True)
   ```
2. **Pre-Commit Working Tree Cleanliness:** Automated verification checks enforce that `tests/tmp/` is empty (`git status --porcelain tests/tmp` returns clean). Any test run leaving residual files in `tests/tmp/` is classified as a test failure.

---

## 5. Visual Studio Code Dormancy & Extension Hygiene

Visual Studio Code extensions migrated from C: to `E:\Migrated_C_Drive\.vscode\extensions` represent a significant consumer of physical disk space (~6.8 GB logical).

### 5.1 Dual-Mode Operation (`vscode-lite` vs `vscode-full`)
- **`vscode-lite` Mode:** Configures the Windows user environment (`VSCODE_EXTENSIONS=E:\Migrated_C_Drive\.vscode\extensions-lite`) to load only essential syntax and language tools (15 extensions). Heavy AI models, language servers, and database toolchains remain completely dormant.
- **`vscode-full` Mode:** Restores the full extension directory (55 extensions) for full-stack database and AI workflows.
- **Safety Rule:** Mode switching modifies environment variables and registry pointers without modifying or deleting extension files on disk.

### 5.2 Safe Extension Pruning Protocol
1. **Obsolete Version Detection:** VS Code marks superseded extension versions in `.obsolete` (JSON index). Extensions must never be deleted unless they appear in `.obsolete` AND their process host is not running.
2. **Lossless NTFS Compression Protocol:** For dormant extensions that must remain available on demand (e.g., `openai.chatgpt`, staged update directories `.da705229...`, `ms-mssql.mssql`), transparent NTFS compression (`compact /c /s:<dir> /a`) must be applied. This yields a 2.0x to 2.5x physical footprint reduction with zero impact on extension functionality and 100% cryptographic SHA-256 integrity.

---

## 6. Proactive Storage Monitoring & Alerting Thresholds

The following early-warning matrix defines the automated monitoring triggers across workstation volumes:

| Storage Metric | Healthy Baseline | Warning Level | Critical Action Threshold | Corrective Governance Action |
| :--- | :--- | :--- | :--- | :--- |
| **C: Free Space** | > 30 GiB | < 25 GiB | < 15 GiB | Trigger `ulvo cache clear --python`, inspect `%TEMP%`, audit crash dumps. |
| **E: Free Space** | > 25 GiB | < 20 GiB | < 12 GiB | Run ULVO cache preview, audit `target/debug`, compress stale audit logs. |
| **Vault Unique Physical** | < 28 GiB | > 32 GiB | > 35 GiB | Audit for unlinked environment packages; verify hardlink reference counts. |
| **ULVO `target/` Size** | < 1.5 GiB | > 3.0 GiB | > 5.0 GiB | Run `execute_physical_reclamation.py --apply` during quiet period. |
| **Audit Logs (`docs/audit`)** | < 200 MB | > 500 MB | > 1.0 GiB | Apply transparent NTFS compression to raw JSON/JSONL diagnostic dumps. |
| **`tests/tmp/` Artifacts** | 0 bytes | > 10 MB | > 50 MB | Teardown leak violation; fail test harness CI immediately. |

---

## 7. Operational Checklist for Future Milestones

Before concluding any future engineering milestone, the executing agent must perform the following validation pipeline:

- [ ] **Process Check:** Verify no background compiler or debugger instances remain running (`Get-Process cargo, rustc, link, Code`).
- [ ] **Working Tree Check:** Assert `git status --porcelain` is clean (no orphaned test fixtures or build dumps).
- [ ] **Hash Verification:** Assert `bin/ulvo.exe` SHA-256 matches canonical digest `9542dc0cec3e4a7b6b928ee7525f4fb8f3feb88ef77acfcec71d230e7daf34c4`.
- [ ] **Protected Project Verification:** Assert `CrossModalLab` PyTorch CUDA runtime functions (`torch.cuda.is_available() == True`) and all 358 unittests pass.
- [ ] **Evidence Packaging:** Package deliverables, test logs, and SHA-256 manifests into an immutable evidence archive.
