# ULVO — Final CLI Presentation Deployment Safety Correction Report

**Audit Date:** 2026-11-08  
**Component:** `crates/ulvo-cli` & Deployment Subsystem  
**Source Commit:** `ec3765f1e8ad283f0cb45e672cf16bf47ec66615`  
**Transaction Script:** `scripts/deploy_ulvo_cli_safe.ps1`  
**Durable Journal:** `docs/audit/deployment_journal_cli_presentation_20261108.json`  
**Acceptance Harness:** `scripts/verify_candidate_acceptance.ps1`  
**Status:** FULLY QUALIFIED & REHEARSED — AWAITING OPERATOR AUTHORIZATION  

---

## 1. Executive Summary

This report establishes a corrected, Windows-safe, journaled deployment mechanism for the qualified terminal-presentation candidate (`ulvo.exe`), completely replacing prior non-atomic multi-step procedures (`Move-Item` / `Copy-Item -Force` / `File.Copy(..., overwrite=true)`).

All safeguards mandated by team governance and the mission directive have been implemented and verified:
1. **Atomic File Replacement:** Leverages Win32 `ReplaceFileW` via .NET `[System.IO.File]::Replace`, executing an atomic directory-entry swap on volume E: where the target executable is never absent from disk.
2. **CLI-Only Scope:** Established that the candidate CLI is 100% binary and IPC-compatible with the running agent. The agent (`ulvo-agent.exe`) is untouched.
3. **Vault Resource Protection:** Inspected `vault\bin\ulvo.exe` and confirmed it is an independent, non-linked executable outside PATH. It is excluded from deployment.
4. **Collision-Free Backup Preservation:** Designed unique, monotonic backup paths (`bin/ulvo.exe.bak_20261108_ae113bb2`) that never overwrite historical rollback copies.
5. **Rollback Rehearsal:** Successfully executed and verified atomic replacement and byte-exact restoration on volume E: fixtures across both PowerShell 5.1 and PowerShell 7.
6. **Acceptance Harness Validation:** Verified all 7 capability dimensions across both PowerShell 5.1 and PowerShell 7 without helper-name collisions.
7. **Strict Non-Replacement Invariant:** The installed global binary (`bin/ulvo.exe`) has **NOT** been replaced.

---

## 2. Cryptographic Hashes & Binary Identities

| Entity | Filesystem Path | Expected SHA-256 Digest | Observed SHA-256 Digest | Status |
|:---|:---|:---|:---|:---:|
| **Candidate CLI** | `target\release\ulvo.exe` | `310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4` | `310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4` | **MATCH** |
| **Installed CLI** | `bin\ulvo.exe` | `ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b` | `ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b` | **UNTOUCHED** |
| **Installed Agent** | `bin\ulvo-agent.exe` | `41154819ab79ded350bc9aae93bf761001262efaf623614a25ee29a87fe88f00` | `41154819ab79ded350bc9aae93bf761001262efaf623614a25ee29a87fe88f00` | **UNTOUCHED** |
| **Vault Binary** | `vault\bin\ulvo.exe` | N/A (Independent) | `aaec8149121809b329fce0249e1a9bba4e479496c6ba4f3f22d9f802769c7d2d` | **UNTOUCHED** |

---

## 3. Source & Agent Compatibility Findings

A comprehensive code diff was performed between the currently deployed commit (`0232a25`) and candidate HEAD (`ec3765f`):
1. **Diff Scope:** Across the entire repository, only three Rust source files were modified:
   - `crates/ulvo-cli/src/main.rs`: Doc comments added for `--json`, `--vault-root`, and `--config-root`.
   - `crates/ulvo-cli/src/help.rs`: Grouped help formatting aligned to column 17; visible aliases appended.
   - `crates/ulvo-cli/src/presentation.rs`: Win32 `enable_vt()` called in `Color::Auto`; `terminal::utf8()` expanded to recognize `WT_SESSION`, `TERM_PROGRAM`, and modern `TERM`; `wrap_help_line` implemented with hanging indent.
2. **IPC Protocol Invariance:**
   - Protocol version remains 2.
   - Zero lines of code were modified in `crates/ulvo-agent/`, `crates/ulvo-core/`, `crates/ulvo-services/agent_ipc.rs`, or `crates/ulvo-adapters/agent_process.rs`.
   - Data structures, serialization formats, named pipe endpoints, and token authentication mechanisms are 100% identical.
3. **Verdict:** Candidate `ulvo.exe` (`310153fc...`) is 100% drop-in compatible with the active installed `ulvo-agent.exe` (`41154819...`). Redploying or restarting the background agent is unnecessary and strongly avoided.

---

## 4. Deployment Target Inventory & Vault Scope

### 4.1 Target Inventory
- **Single Deployment Target:** `E:\Workspace\Active\ULVO\bin\ulvo.exe`.
  - Native NTFS FileID: `0x00000000000000000018000000050af7`
  - Hardlink count: 1
  - Volume: `E:\`
  - Global Command Resolution: `Get-Command ulvo` resolves strictly to this executable.

### 4.2 Inspection of `vault\bin\ulvo.exe`
- **Native NTFS FileID:** `0x00000000000000000a10000000057912`
- **Hardlink count:** 1
- **File Length:** 7,440,442 bytes (vs `bin\ulvo.exe` 9,160,884 bytes)
- **Hash:** `aaec8149121809b329fce0249e1a9bba4e479496c6ba4f3f22d9f802769c7d2d`
- **Finding:** `vault\bin\ulvo.exe` is an independent legacy executable dated October 20, 2026. It is NOT in PATH, NOT a hardlink, and NOT a junction. Modifying it during global CLI deployment is unsafe and violates vault isolation. It is strictly excluded from deployment.

---

## 5. Journaled Transaction Design

### 5.1 Flaws in Prior Proposals
- `File.Copy(..., overwrite=true)` and `Copy-Item -Force` are non-atomic: if an application is running or a write fails halfway, the destination executable is truncated or locked, causing catastrophic downtime.
- Multi-step `Move-Item Target -> Previous` followed by `Move-Item Staging -> Target` leaves an observable time window where `bin/ulvo.exe` does not exist on disk, breaking concurrent invocations.

### 5.2 Corrected Atomic Mechanism
The new tool (`scripts/deploy_ulvo_cli_safe.ps1`) uses Win32 `ReplaceFileW` via .NET `[System.IO.File]::Replace`:
```powershell
[System.IO.File]::Replace($stagePath, $targetPath, $backupPath, $true)
```
- **Same-Volume Staging:** Candidate is staged at `E:\Workspace\Active\ULVO\bin\ulvo.exe.staging_310153`.
- **Atomic Swap:** NTFS atomically updates the directory index entry for `bin\ulvo.exe`, simultaneously moving the old target to `bin\ulvo.exe.bak_20261108_ae113bb2` and promoting the staged file to `bin\ulvo.exe`.
- **Zero Absence Window:** At no time is `ulvo.exe` missing from the filesystem.
- **Quiescence Verification:** Checks `Get-Process *ulvo*` (fails closed if running; never force-terminates) and tests exclusive `FileShare.None` lock before touching files.
- **Durable Journaling:** State transitions (`PLANNED` -> `PREFLIGHT_VERIFIED` -> `STAGED` -> `COMMITTED`) are durably written to `docs/audit/deployment_journal_cli_presentation_20261108.json`.

---

## 6. Rollback Rehearsal Results

Executed via `scripts/deploy_ulvo_cli_safe.ps1 -RehearseRollback` on volume E: fixture directory (`target/rehearsal_safe_deploy`):
- **PowerShell 5.1:**
  - Staging hash verified: PASS
  - Win32 `[System.IO.File]::Replace` execution: PASS
  - Post-replacement candidate hash match: PASS
  - Backup creation and hash match (`ae113bb2...`): PASS
  - Atomic rollback restoration: PASS
  - Restored target hash verified byte-for-byte: PASS
  - Verdict: **PASS**
- **PowerShell 7 (`pwsh.exe`):**
  - All 6 rehearsal stages executed with identical byte-exact fidelity: PASS
  - Verdict: **PASS**

---

## 7. Acceptance Harness Verification

Executed via `scripts/verify_candidate_acceptance.ps1` against candidate `target/release/ulvo.exe`:
- Avoided helper-name collision with PowerShell's `Clear-Item` alias (`cli`).
- Tested across both PowerShell 5.1 and PowerShell 7:

| Capability Dimension | PowerShell 5.1 | PowerShell 7 | Criteria | Status |
|:---|:---:|:---:|:---|:---:|
| **Default Dashboard** | PASS | PASS | Displays version 1.2.0, resolves vault, status | PASS |
| **Grouped Help** | PASS | PASS | 5 command groups, column 17 align, visible aliases, doc comments | PASS |
| **ANSI Color & Precedence** | PASS | PASS | 32 escapes (`always`), 0 escapes (`no-color`), 0 escapes (`NO_COLOR=1`) | PASS |
| **Unicode & ASCII Fallback** | PASS | PASS | `◆` in `WT_SESSION`; strict `* ULVO` under `--ascii` | PASS |
| **JSON Purity** | PASS | PASS | Valid JSON, `schema_version = 1`, 0 ANSI escapes | PASS |
| **Subcommands (`ls`, `env`)** | PASS | PASS | JSON and human outputs exit code 0 | PASS |
| **Agent Protocol Compatibility** | PASS | PASS | `agent status --json` query succeeds with valid schema | PASS |
| **OVERALL VERDICT** | **PASS** | **PASS** | 100% parity across shells | **PASS** |

---

## 8. Protected Resource Verification

- **CrossModalLab (`E:\Workspace\Active\CrossModalLab`):**
  - Python environment: `env_crossmodallab_260321b07610`
  - PyTorch 2.6.0+cu124 on NVIDIA GeForce RTX 2050 GPU verified (`Tensor sum = 4096.0`).
  - Unit test suite: 358 unittests passed in 17.23s with 0 failures.
- **Vault Reserves & Registries:** Unmodified and integral.

---

## 9. Remaining Blockers & Operator Authorization Gate

1. **Working Tree Cleanliness:** Working tree is clean (`git status --porcelain` empty).
2. **Preflight State:** Preflight transaction journal is generated and in state `READY_FOR_OPERATOR_APPROVAL`.
3. **Execution Command (Awaiting Approval):**
   ```powershell
   & "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -ExecutionPolicy Bypass -File "E:\Workspace\Active\ULVO\scripts\deploy_ulvo_cli_safe.ps1" -Apply
   ```
4. **Emergency Rollback Command (If Ever Needed):**
   ```powershell
   & "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -ExecutionPolicy Bypass -File "E:\Workspace\Active\ULVO\scripts\deploy_ulvo_cli_safe.ps1" -Rollback
   ```
