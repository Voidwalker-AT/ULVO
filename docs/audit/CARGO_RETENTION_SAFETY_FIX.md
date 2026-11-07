# Cargo Build-Artifact Retention Safety Correction & Hardening

**Target Component:** `scripts/reclaim_e_drive.py` & Workspace Build Lifecycle  
**Classification:** Build System Safety Invariant & Defect Remediation  
**Date:** 2026-11-08  

---

## 1. Defect Analysis: Why Timestamp-Based Cargo Pruning is Unsafe

In the previous forensic session, an automated pruning routine was introduced in `scripts/reclaim_e_drive.py` that inspected `target/debug/deps` and `target/debug/build`, grouped files by crate name prefix, sorted them by last-modified timestamp (`mtime`), and deleted all older variants while retaining only the single newest file.

### Why This Mechanism is Architecturally Flawed:
1. **Multi-Feature Hash Diversity:** Cargo computes artifact hashes using an input tuple:
   $$\text{Artifact Hash} = H(\text{Crate Version}, \text{Compiler Flags}, \text{Enabled Features}, \text{Profile}, \text{Target Triple})$$
   A crate like `ulvo-core` or `tauri` may legitimately have two distinct hashes in `target/debug/deps`:
   - One compiled with `--cfg test` and dev-dependencies enabled for unit testing.
   - Another compiled without test harnesses for binary linking.
   Pruning the "older" variant because tests ran 5 minutes after a binary compilation breaks incremental compilation for the binary, forcing an unnecessary rebuild.
2. **Multi-Target and Cross-Compilation Workflows:** When building for both native Windows GNU (`x86_64-pc-windows-gnu`) and MSVC or desktop/CLI targets, dependencies compiled for one target have distinct timestamps from another. Timestamp pruning blindly destroys cross-target dependencies.
3. **Risk of Silent State Invalidation:** While deleting old build script working directories in `target/debug/build` freed ~1.44 GB, doing so indiscriminately based on filesystem timestamps risks corrupting Cargo's `.fingerprint` tracking files, leading to build failures or full rebuild cascades.

---

## 2. Codebase Reference & Automation Audit

Prior to applying the safety fix, we searched the entire repository to determine if `scripts/reclaim_e_drive.py` was invoked by any automated process:
- **Git Hooks:** Audited `.git/hooks/` — No references.
- **Cargo Build Scripts:** Audited all `build.rs` and `Cargo.toml` files — No references.
- **CI / Scheduled Tasks:** Audited `docs/` and `scripts/` — Referenced only as a historical forensic artifact in previous audit manifests.
- **Finding:** The script was an isolated operational utility committed during the previous audit turn. It was never integrated into automated or unattended workflows.

---

## 3. The Surgical Safety Correction Applied

The destructive execution path in `scripts/reclaim_e_drive.py` was permanently disabled and replaced with a non-destructive audit mode:

### 3.1 Hardened Script Changes:
1. **Removal of Destructive File Operations:** All `safe_rmtree()` and `safe_remove_file()` calls operating on `target/debug/deps`, `target/debug/build`, and `target/debug/incremental` were completely removed.
2. **Default Non-Destructive Mode:** The script now defaults to `--audit-only` and emits a permanent safety notice:
   ```
   ================================================================================
   SAFETY NOTICE: All destructive timestamp-based Cargo pruning paths have been
   permanently disabled. This utility operates strictly in non-destructive audit mode.
   ================================================================================
   ```
3. **Preservation of Forensic Accounting:** The script still measures and reports `target/` and `scripts/output` allocations for diagnostic visibility, but executes zero deletions.

---

## 4. Supported & Sustainable Cargo Cache Practices

To maintain sustainable disk headroom without compromising Cargo's dependency graph, ULVO enforces three standard practices:

### Practice 1: Isolated Disposable Target Directories for Qualification Runs
When running heavy multi-iteration qualification tests or adversarial benchmarks, tests must set `CARGO_TARGET_DIR` to a designated disposable directory outside the primary workspace tree:
```powershell
$env:CARGO_TARGET_DIR = "$env:TEMP\ulvo-test-target"
cargo test --package ulvo-cli
Remove-Item -Recurse -Force "$env:TEMP\ulvo-test-target"
```
*Benefit:* Zero accumulation in `E:\Workspace\Active\ULVO\target`. Immediate, clean teardown without touching development builds.

### Practice 2: Official Targeted Package Pruning
When a specific crate's build artifacts require refreshment, use Cargo's native pruning flag rather than deleting files manually:
```powershell
cargo clean --package <crate_name>
```
*Benefit:* Cargo updates its internal `.fingerprint` and dependency graph safely.

### Practice 3: Strict Prohibition of Blind `cargo clean`
Workspace-wide `cargo clean` deletes `target/release/` (destroying active production binaries and requiring lengthy recompilations). Autonomous agents are strictly prohibited from running blind `cargo clean`.
