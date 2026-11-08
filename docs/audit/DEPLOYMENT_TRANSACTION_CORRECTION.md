# ULVO — Deployment Transaction Defect Correction & Safety Verification Report

**Audit Date:** 2026-11-08  
**Component:** `crates/ulvo-cli` Deployment Tooling ([`scripts/deploy_ulvo_cli_safe.ps1`](file:///e:/Workspace/Active/ULVO/scripts/deploy_ulvo_cli_safe.ps1))  
**Source Commit:** `4d47e1a8bd496a44c16915fa40d1952238c8a40a`  
**Durable Journal:** [`docs/audit/deployment_journal_cli_presentation_20261108.json`](file:///e:/Workspace/Active/ULVO/docs/audit/deployment_journal_cli_presentation_20261108.json)  
**Active Planned Transaction ID:** `tx_20261108_1eedc948`  
**Installed Acceptance Harness:** [`scripts/verify_candidate_acceptance.ps1`](file:///e:/Workspace/Active/ULVO/scripts/verify_candidate_acceptance.ps1)  
**Execution Environments:** Windows PowerShell 5.1 & PowerShell 7.5  
**Deployment Status:** PREFLIGHT PLANNED (`tx_20261108_1eedc948`) — ZERO BINARIES MUTATED — AWAITING OPERATOR APPROVAL  

---

## 1. Executive Summary

This report establishes the complete closure of all deployment transaction and recovery gaps in the ULVO CLI safe deployment subsystem ([`scripts/deploy_ulvo_cli_safe.ps1`](file:///e:/Workspace/Active/ULVO/scripts/deploy_ulvo_cli_safe.ps1)).

All gaps were resolved strictly within the deployment tooling layer without modifying or rebuilding the qualified Rust candidate binary (`target/release/ulvo.exe` at `310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4`).

A 20-scenario adversarial rehearsal suite was implemented on volume `E:` exercising every filesystem boundary, partial write, lock contention, stale plan, and journal-behind-filesystem condition. The suite achieved 100% pass rates across both Windows PowerShell 5.1 and PowerShell 7.5.

The global installed CLI (`bin/ulvo.exe`), background agent (`bin/ulvo-agent.exe`), and vault binary (`vault/bin/ulvo.exe`) remain **100% untouched**.

---

## 2. Core Recovery Gaps Closed

### Gap 1: Strict Journal State Enforcement Before Apply
* **Problem:** Previous implementations could reconstruct or load a transaction ID without rigorously validating that the persisted journal was in an approved pre-deployment state.
* **Resolution:** In `-Apply`:
  1. Requires an existing journal in stage `PLANNED` and status `READY_FOR_OPERATOR_APPROVAL`.
  2. Enforces exact approved transaction identity matching `transaction_id`.
  3. Verifies expected candidate and installed hashes recorded in the journal against cryptographic constants (`310153fc...` and `ae113bb2...`).
  4. Verifies expected target, staging, and backup paths match filesystem ground truth and volume boundaries.
  5. Refuses existing unfinished, completed, interrupted, or inconsistent transactions (`IN_PROGRESS`, `STAGING`, `STAGED`, `REPLACE_INTENT`, `ACCEPTANCE_PENDING`, `RECOVERY_BLOCKED`).
  6. Re-checks that designated staging and backup files do not pre-exist, and scans for unrecovered staging artifacts in `bin/`.
  7. Re-verifies native NTFS `FileId` and quiescence immediately before staging.
  8. Never overwrites recovery evidence to start a new deployment.

### Gap 2: Removal of Historical Backup Fallback
* **Problem:** Previous rollback logic fell back to scanning `bin/` for the newest matching `ulvo.exe.bak_*_ae113bb2*` file if the journal backup was not immediately found, potentially adopting an unrelated or stale backup.
* **Resolution:**
  1. Historical backup fallback has been **completely removed**.
  2. Rollback requires an explicit, verified transaction journal recording `backup_path`.
  3. If the recorded backup file is missing, changed, or inconsistent, execution stops safely and refuses to infer ownership from filename, timestamp, or hash alone.
  4. All historical backups remain preserved and immutable on disk.

### Gap 3: Interruption-Boundary Recovery & `REPLACE_INTENT`
* **Problem:** If a process died during or around `[System.IO.File]::Replace`, journal state could desynchronize from the true filesystem state (the "journal-behind-filesystem" condition).
* **Resolution:**
  1. Introduced durable `REPLACE_INTENT` state flushed to disk (`Flush($true)`) before `ReplaceFileW`.
  2. Recovery evaluates ground truth on disk (target presence/hash, staging presence/hash, backup presence/hash, quiescence) rather than assuming journal state proves filesystem operations occurred.
  3. **Boundary Handlers:**
     - *Before staging / During staging:* Partial staging unlinked; original target untouched; marked `RECOVERED_ORIGINAL_INTACT`.
     - *After staging:* Staging file unlinked; original target untouched; marked `RECOVERED_ORIGINAL_INTACT`.
     - *After REPLACE_INTENT before swap:* Target is original, backup not yet created; unlinks staging; marked `RECOVERED_ORIGINAL_INTACT`.
     - *After REPLACE_INTENT after swap (journal behind filesystem):* Target was swapped to candidate, backup was created with original hash, staging consumed; recovery recognizes swap, tests quiescence, performs recovery swap from backup to restore original target, and records `INTERRUPTED_RECOVERED_TO_ORIGINAL`.
     - *During acceptance pending / acceptance failed:* Restores original target from backup; records `INTERRUPTED_RECOVERED_TO_ORIGINAL`.
     - *During rollback / repeated recovery:* Idempotent no-op when target is already original.
  4. Never deletes uncertain staging or recovery files.
  5. Any unknown or non-quiescent state produces `RECOVERY_BLOCKED` and retains all evidence.

---

## 3. Cryptographic Invariants & Baseline Status

All binary identities have been verified on disk:

| Component | Filesystem Path | Expected SHA-256 Digest | Observed SHA-256 Digest | Native NTFS FileID | Status |
|:---|:---|:---|:---|:---:|:---:|
| **Candidate CLI** | `target\release\ulvo.exe` | `310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4` | `310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4` | `0x52e06` | **QUALIFIED CANDIDATE** |
| **Installed CLI** | `bin\ulvo.exe` | `ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b` | `ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b` | `0x50af7` | **UNTOUCHED ORIGINAL** |
| **Installed Agent**| `bin\ulvo-agent.exe` | `41154819ab79ded350bc9aae93bf761001262efaf623614a25ee29a87fe88f00` | `41154819ab79ded350bc9aae93bf761001262efaf623614a25ee29a87fe88f00` | `0x50af9` | **UNTOUCHED COMPATIBLE**|
| **Vault Binary** | `vault\bin\ulvo.exe` | N/A (Independent Resource) | `aaec8149121809b329fce0249e1a9bba4e479496c6ba4f3f22d9f802769c7d2d` | `0x57912` | **UNTOUCHED INDEPENDENT**|

---

## 4. 20-Scenario Adversarial Rehearsal Suite Results

The rehearsal suite runs on volume `E:` in `target\rehearsal_safe_deploy_suite`, exercising real NTFS file replacements:

| Scenario | Objective | PS 5.1 | PS 7.5 | Status |
|:---|:---|:---:|:---:|:---:|
| **1. Normal Deployment** | Full flow: Stage -> Replace -> Intent -> Pending -> Acceptance -> Accepted | PASS | PASS | **VERIFIED** |
| **2. Acceptance Failure** | Target fails acceptance -> auto-rolls back to original | PASS | PASS | **VERIFIED** |
| **3. Interrupted Before Staging** | Journal in `STAGING`, no staging file -> cleans state, leaves target original | PASS | PASS | **VERIFIED** |
| **4. Interrupted During Staging** | Partial staging file -> cleans partial staging, leaves target original | PASS | PASS | **VERIFIED** |
| **5. Interrupted After Staging** | Staging complete -> cleans staging, leaves target original | PASS | PASS | **VERIFIED** |
| **6. Interrupted REPLACE_INTENT (Before Swap)** | Journal in `REPLACE_INTENT`, target is original, backup absent -> cleans staging | PASS | PASS | **VERIFIED** |
| **7. Interrupted REPLACE_INTENT (After Swap)** | Journal in `REPLACE_INTENT`, target is candidate, backup present -> restores original | PASS | PASS | **VERIFIED** |
| **8. Acceptance Pending Recovery** | Journal in `ACCEPTANCE_PENDING` -> restores original from backup | PASS | PASS | **VERIFIED** |
| **9. Explicit Rollback** | Target is deployed candidate -> `-Rollback` restores original hash | PASS | PASS | **VERIFIED** |
| **10. Repeated Rollback** | Target is already original -> idempotent no-op (0 mutations) | PASS | PASS | **VERIFIED** |
| **11. Missing Recorded Backup** | Backup deleted -> Rollback fails safely, refuses historical fallback | PASS | PASS | **VERIFIED** |
| **12. Unrelated Historical Backup** | Older `*.bak_*` in folder -> strictly ignored, fails safely | PASS | PASS | **VERIFIED** |
| **13. Stale Approved Plan** | Candidate hash modified after plan -> Apply fails closed | PASS | PASS | **VERIFIED** |
| **14. Existing Unfinished Transaction** | Journal in `IN_PROGRESS` or `REPLACE_INTENT` -> Apply & Plan refuse to overwrite | PASS | PASS | **VERIFIED** |
| **15. Modified Staging File** | Staging file altered before replace -> Apply aborts before swap | PASS | PASS | **VERIFIED** |
| **16. Corrupted Journal** | Malformed JSON in journal -> handled safely without unhandled crashes | PASS | PASS | **VERIFIED** |
| **17. Repeated Recovery** | Running recovery a second time when target is original -> clean no-op | PASS | PASS | **VERIFIED** |
| **18. Concurrent Invocation** | Second process blocked immediately upon exclusive lock collision | PASS | PASS | **VERIFIED** |
| **19. Locked Target** | Target file handle held open -> quiescence check fails closed gracefully | PASS | PASS | **VERIFIED** |
| **20. Changed Native File Identity** | Target FileID changed -> Apply fails closed before swap | PASS | PASS | **VERIFIED** |

---

## 5. Active Preflight Plan

Execution of `scripts/deploy_ulvo_cli_safe.ps1 -Plan` generated durable transaction journal `docs/audit/deployment_journal_cli_presentation_20261108.json`:
- **Transaction ID:** `tx_20261108_1eedc948`
- **Candidate Digest:** `310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4`
- **Installed Digest:** `ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b`
- **Designated Staging Path:** `E:\Workspace\Active\ULVO\bin\ulvo.exe.staging_tx_20261108_1eedc948_310153`
- **Designated Backup Path:** `E:\Workspace\Active\ULVO\bin\ulvo.exe.bak_tx_20261108_1eedc948_ae113bb2`
- **Quiescence Status:** Verified (0 active processes, exclusive handle open succeeded)
- **Transaction State:** `READY_FOR_OPERATOR_APPROVAL`
