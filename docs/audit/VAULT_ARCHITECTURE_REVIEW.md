# ULVO Vault Architecture & Foundational Invariants Review

**Review Date:** November 7, 2026  
**Audited Codebase:** ULVO (`master` / `codex/acceptance-harness-requalification`)  
**Scope:** Architecture evaluation against the five core invariants, single-vault compliance, and long-term storage design.  

---

## 1. Architectural Verdict

> **VERDICT: SOUND BUT INEFFICIENT IN SPECIFIC AREAS & MISSING LIFECYCLE RECLAMATION AUTOMATION**

The fundamental conceptual design of ULVO—a centralized immutable package store that materializes isolated project environments on demand via NTFS hardlinks—is **acoustically sound and well-suited for high-density Windows development**.

However, the architecture suffers from four concrete implementation defects:
1. **Unenforced Package Store Immutability:** Shared store files lack the Win32 `FILE_ATTRIBUTE_READONLY` flag, risking cross-project contamination if a hardlinked dependency is modified in place.
2. **Missing Automated Garbage-Collection Coupling:** Deleting an environment decrements file link counts from 2 to 1 without freeing physical clusters because `vault/packages/python/uv-cache/archive-v0` holds the remaining link. Cache pruning must be married to environment reclamation.
3. **Interactive Inspection Latency Degraded by Synchronous Deep Scanning:** `ulvo env ls` executes recursive file handle queries across >217,000 files and sequential PowerShell CIM process queries for every environment, causing a 179-second interactive listing delay.
4. **Volume Boundary Blindness:** Hardlink deduplication cannot span volumes (C: to E:). Workstation tools and caches residing on C: cannot share physical clusters with the E: vault, leading to duplicate stores for uv, MSYS2, and HuggingFace models.

---

## 2. Invariant Evaluation Matrix

### Invariant 1: STORE ONCE
- **Intended Behavior:** Any version of a runtime, toolchain, compiler, or dependency package exists exactly once in physical allocation.
- **Observed Machine State:**
  - **PARTIAL PASS / DEFECTIVE CACHE RETENTION.**
  - PyTorch `2.6.0+cu124` is shared cleanly across 7 projects via NTFS hardlinks (`FileIndex = 1781131527585792`).
  - However, `vault/packages/python/uv-cache/archive-v0` retains **4 unreferenced PyTorch distributions** totaling 7.93 GB logical / 3.69 GB physical allocation with `nlink=1`.
  - External to ULVO, duplicate runtimes exist on C: (Python 3.10, 3.11, 3.13, MSYS2 20240727: 5.10 GB, and Scoop uv cache: 5.01 GB) because external installers operate outside ULVO's governance.

### Invariant 2: ISOLATE PER PROJECT
- **Intended Behavior:** Each project environment is strictly isolated. One project's mutations or execution states can never contaminate or alter another project's dependencies.
- **Observed Machine State:**
  - **CONDITIONAL PASS / CRITICAL IMMUTABILITY GAP.**
  - Environments reside in isolated subdirectories (`vault/environments/python/env_<id>`) with unique virtualenv metadata.
  - However, because hardlinked files in `vault/packages/python/shared` have `IsReadOnly = false`, a write to `Lib/site-packages/<pkg>` in one environment immediately alters the shared inode, mutating all other environments hardlinked to that package.
  - **Remediation Required:** The materialization engine must apply `FILE_ATTRIBUTE_READONLY` (0x01) to all shared files and enforce copy-on-write ("break link on write") for any editable or dynamic package mutation.

### Invariant 3: MATERIALIZE ON DEMAND
- **Intended Behavior:** Ephemeral environments materialize quickly for execution and dissolve immediately upon completion, leaving only persistent projects lingering.
- **Observed Machine State:**
  - **FAILED IN PRACTICE / ACCUMULATION OF ABANDONED ENVIRONMENTS.**
  - While `ulvo run` supports ephemeral reclamation, 13 environments linger permanently in the vault.
  - 5 environments are completely abandoned/orphaned:
    - 4 AstraRun environments (`1814ec4bfeff`, `5e13532fa951`, `c07fadbcb0d1`, `e65c81f8b247`) whose original project path `E:\Workspace\Agents\AstraRun-Anti` was deleted.
    - 1 CrossModalLab environment (`a4872f01b9da`) from October 20 with no ownership record.
  - **Root Cause:** Environment reclamation is reactive, requiring explicit `ulvo env reclaim` or project runs. Background agent reconciliation has not been pruning orphaned environments whose project paths no longer exist on disk.

### Invariant 4: EXECUTE THROUGH ULVO
- **Intended Behavior:** The ULVO gateway is the single authoritative dispatch mechanism, ensuring correct toolchains, GPU leases, and environment variables are injected.
- **Observed Machine State:**
  - **PASS FOR ULVO CLI / BLOCKED SYSTEM-WIDE.**
  - `ulvo exec <tool>` and `ulvo run -- <cmd>` function correctly and isolate executions.
  - However, external applications (VSCode, Windows Terminal, user PowerShell sessions) bypass ULVO because external Python, Node, Go, and MSYS2 installations remain on system PATH.
  - ULVO cannot safely force system-wide PATH hijacking without violating Windows application management boundaries.

### Invariant 5: RECLAIM SAFELY
- **Intended Behavior:** Reclamation verifies process quiescence, honors leases, and guarantees zero data loss or research environment disruption.
- **Observed Machine State:**
  - **PASS FOR SAFETY / DEFECTIVE PERFORMANCE.**
  - Safety gates successfully prevented destruction of `env_crossmodallab_260321b07610` (protected by `manifest.toml` policy).
  - Reclamation checks correctly inspect Toolhelp32 snapshots and lease files.
  - However, the supplementary process inspection invokes `powershell.exe Get-CimInstance Win32_Process` once per environment, adding 12–26 seconds of process startup latency to routine checks.

---

## 3. Single-Vault Architecture Verification

### Current Workstation Configuration
- Authoritative Vault Root: `E:\Workspace\Active\ULVO\vault`
- Configuration Root: `E:\Workspace\Active\ULVO\config`
- Config File: `E:\Workspace\Active\ULVO\config\preferences.json` (`{"vault_path": "E:\\Workspace\\Active\\ULVO\\vault"}`)
- Precedence Order Verified in `ulvo-adapters/src/platform_config.rs`:
  1. CLI Flag (`--vault-root <PATH>`)
  2. Environment Variable (`ULVO_VAULT_ROOT`)
  3. Installation Config (`config/preferences.json` adjacent to exe/target)
  4. User Known Folder (`AppData/Local/ULVO/preferences.json`)
  5. Fallback Default (`AppData/Local/ULVO/vault`)

### Secondary Root Audit (`C:\Users\hp\AppData\Local\ULVO`)
- Content: `logs/` and a near-empty `vault/` stub (`packages/cas` and `packages/python/uv-cache` with 1 msgpack file).
- Size: < 50 KB.
- Verdict: Abandoned fallback from pre-configuration test runs. Safe to retire once confirmed no external processes reference it.

### Multi-Volume Boundary Limitations
- Hardlinks are strictly intra-volume. A file on `E:` cannot hardlink to `C:`.
- This means developer resources on `C:` (e.g., Scoop `uv` cache: 5.01 GB, MSYS2: 5.10 GB, Hugging Face hub: 3.48 GB) **cannot be physically deduplicated against the E: vault using hardlinks**.
- To achieve workstation-wide deduplication, external tools must either:
  a) Be configured to use the E: vault paths directly (e.g., `UV_CACHE_DIR=E:\Workspace\Active\ULVO\vault\packages\python\uv-cache`, `HF_HOME=E:\cache\huggingface`), or
  b) Be retired in favor of ULVO gateway execution.

---

## 4. Recommended Long-Term Vault Architecture Improvements

1. **Integrated Immutability Gate (Read-Only Bit Enforcement):**
   When `ulvo-adapters` extracts wheels into `packages/python/shared` or `packages/python/uv-cache/archive-v0`, recursively apply `SetFileAttributesW(path, FILE_ATTRIBUTE_READONLY)`. During materialization, verify read-only attributes are intact.
2. **Coupled CAS / Cache Garbage Collection:**
   When an environment is reclaimed, trigger an automatic reference decrement in a centralized SQLite or JSON transaction ledger. If link count drops to 1, mark the underlying package archive as a candidate for immediate physical cluster reclamation.
3. **Decoupled Two-Tier Environment Listing:**
   Separate fast metadata listing (`ulvo env ls` -> reads `.ulvo_ownership.json` and in-memory Toolhelp32 snapshot, < 50ms) from deep storage allocation audits (`ulvo env audit --deep` -> recursive file handles and physical size calculation).
4. **Single-Pass System Process Reconciliation:**
   Replace the sequential N-times `powershell.exe Get-CimInstance` loop with a single native Windows Toolhelp32 command-line snapshot or a single consolidated batch query.
