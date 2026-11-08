# ULVO — Deployment Transaction Defect Correction & Production Recovery Safety Report

**Audit Date:** 2026-11-08  
**Component:** `crates/ulvo-cli` Deployment Tooling ([`scripts/deploy_ulvo_cli_safe.ps1`](file:///e:/Workspace/Active/ULVO/scripts/deploy_ulvo_cli_safe.ps1))  
**Source Commit:** `dd71d5a898687b1cbb159db43e494101e4a67e2a`  
**Durable Journal:** [`docs/audit/deployment_journal_cli_presentation_20261108.json`](file:///e:/Workspace/Active/ULVO/docs/audit/deployment_journal_cli_presentation_20261108.json)  
**Active Planned Transaction ID:** `tx_20261108_f0caffd7`  
**Installed Acceptance Harness:** [`scripts/verify_candidate_acceptance.ps1`](file:///e:/Workspace/Active/ULVO/scripts/verify_candidate_acceptance.ps1)  
**Execution Environments:** Windows PowerShell 5.1 & PowerShell 7.5  
**Deployment Status:** PREFLIGHT PLANNED (`tx_20261108_f0caffd7`) — ZERO BINARIES MUTATED — AWAITING OPERATOR APPROVAL  

---

## 1. Executive Summary

This report establishes the complete closure and production verification of all deployment transaction, staging verification, and recovery safety gaps in the ULVO CLI safe deployment subsystem ([`scripts/deploy_ulvo_cli_safe.ps1`](file:///e:/Workspace/Active/ULVO/scripts/deploy_ulvo_cli_safe.ps1)).

All defects were resolved strictly within the deployment tooling layer without modifying or rebuilding the qualified Rust candidate binary (`target/release/ulvo.exe` at `310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4`).

A 21-scenario adversarial rehearsal suite was implemented on volume `E:` that **directly invokes the actual production script** in isolated fixture environments. The suite tests all boundary conditions, partial writes, file locking, tampered staging files, replaced native FileIDs, reparse point (symlink/junction) attacks, path escapes, and journal-behind-filesystem states. The suite achieved 100% pass rates across both Windows PowerShell 5.1 (21/21 PASS) and PowerShell 7.5 (21/21 PASS).

The global installed CLI (`bin/ulvo.exe`), background agent (`bin/ulvo-agent.exe`), and vault binary (`vault/bin/ulvo.exe`) remain **100% untouched**.

---

## 2. Core Recovery Defects & Safety Guarantees Closed

### Defect 1: Staging File Deletion Without Ownership & Integrity Verification
* **Observed Problem:** The previous `-Recover` implementation deleted staging files whenever the installed target had the expected original hash, without first establishing staging-file ownership, cryptographic integrity, or reparse status. The same issue occurred after restoring a candidate installation from backup.
* **Production Hardening (`Test-ValidStagingForDeletion`):**
  1. **Canonical Path Boundary Check:** Ensures `[System.IO.Path]::GetFullPath($StagingPath)` is strictly contained within the canonical `$canonicalBinDir` (`E:\Workspace\Active\ULVO\bin`). Rejects traversal attempts (`..`, alternate drives, UNC paths).
  2. **Filename Strict Pattern Match:** Requires filename to strictly match `ulvo.exe.staging_${TxId}_310153`.
  3. **Reparse Point Protection:** Inspects `($item.Attributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0` and rejects NTFS junctions (`mklink /J`) and symbolic links. Never follows or deletes reparse targets.
  4. **Directory Rejection:** Rejects directories masquerading as staging files (`Test-Path -PathType Container`).
  5. **Hardlink Count Check:** Invokes `fsutil hardlink list` to ensure link count is strictly 1. Rejects multi-linked files to prevent deleting shared filesystem entries.
  6. **Cryptographic SHA-256 Match:** Calculates SHA-256 and requires an exact match with the candidate digest (`310153fc...`). Any modified or corrupted staging bytes refuse deletion.
  7. **Native NTFS FileID Verification:** If the journal recorded `staging_identity.FileId`, compares current NTFS 128-bit FileID via `Get-NativeFileIdentity` and blocks deletion if the inode/file ID was substituted.
  8. **Preserve on Discrepancy:** On any validation failure, deletion is strictly aborted, journal stage is transitioned to `RECOVERY_BLOCKED`, status is set to `MANUAL_INTERVENTION_REQUIRED`, and all evidence is preserved on disk.

### Defect 2: Unvalidated Journal Identity & Canonical Paths Before Recovery
* **Observed Problem:** The `-Recover` routine could operate on tampered journals where `staging_path` or `backup_path` escaped canonical directories.
* **Production Hardening:**
  1. Validates journal `schema_version` and `transaction_id` format.
  2. Matches explicit `-TransactionId` parameter when provided.
  3. Validates that recorded `staging_path` and `backup_path` reside strictly within canonical `bin/` without path traversal or directory escaping.
  4. Validates expected filename structures (`*.staging_${txId}_*` and `*.bak_${txId}_*`).

### Defect 3: Historical Backup Fallback Removed
* **Observed Problem:** Previous rollback logic fell back to scanning `bin/` for the newest matching `ulvo.exe.bak_*_ae113bb2*` file if the journal backup was missing, potentially adopting an unrelated or stale backup.
* **Production Hardening:**
  1. Historical backup fallback has been **completely removed**.
  2. Rollback requires an explicit, verified transaction journal recording `backup_path`.
  3. If the recorded backup file is missing, changed, or inconsistent, execution stops safely and refuses to infer ownership from filename, timestamp, or hash alone.
  4. All historical backups remain preserved and immutable on disk.

### Defect 4: Interruption-Boundary Recovery & `REPLACE_INTENT`
* **Observed Problem:** Process crashes during `[System.IO.File]::Replace` could leave journal state desynchronized from disk state ("journal-behind-filesystem").
* **Production Hardening:**
  1. Introduced durable `REPLACE_INTENT` state flushed to disk (`Flush($true)`) before `ReplaceFileW`.
  2. Recovery evaluates ground truth on disk (target presence/hash, staging presence/hash, backup presence/hash, quiescence) rather than assuming journal state proves filesystem operations occurred.
  3. **Boundary Handlers:**
     - *Before staging / During staging:* Partial staging unlinked; original target untouched; marked `RECOVERED_ORIGINAL_INTACT`.
     - *After staging:* Staging file validated and unlinked; original target untouched; marked `RECOVERED_ORIGINAL_INTACT`.
     - *After REPLACE_INTENT before swap:* Target is original, backup not yet created; unlinks validated staging; marked `RECOVERED_ORIGINAL_INTACT`.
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

## 4. 21-Scenario Adversarial Production Rehearsal Suite Results

The rehearsal suite runs on volume `E:` in `target\rehearsal_safe_deploy_suite`, exercising the **actual production script** via child process invocation with `-Root` and `-JournalPath`:

| Scenario | Objective | PS 5.1 | PS 7.5 | Verdict |
|:---|:---|:---:|:---:|:---:|
| **1. Valid Staging Cleanup** | Production `-Recover` validates and unlinks clean staging file | PASS | PASS | **PASS** |
| **2. Modified Staging Bytes** | Corrupted staging bytes refuse deletion; preserved on disk; `RECOVERY_BLOCKED` | PASS | PASS | **PASS** |
| **3. Replaced Staging FileID** | Inode substitution blocked by FileId mismatch; staging preserved | PASS | PASS | **PASS** |
| **4. Reparse Point Substitution** | Staging junction/symlink refused deletion; reparse target untouched | PASS | PASS | **PASS** |
| **5. Canonical Boundary Escape** | Tampered journal staging path outside `bin/` refused | PASS | PASS | **PASS** |
| **6. Interrupted REPLACE_INTENT (Before Swap)** | Target original, unlinks staging, target intact, `RECOVERED_ORIGINAL_INTACT` | PASS | PASS | **PASS** |
| **7. Interrupted REPLACE_INTENT (After Swap)** | Target candidate, swaps backup back to target, `INTERRUPTED_RECOVERED_TO_ORIGINAL` | PASS | PASS | **PASS** |
| **8. Restored Candidate Tampered Staging** | Candidate restored to original from backup, but tampered staging preserved | PASS | PASS | **PASS** |
| **9. Missing Backup on Recover** | Candidate target with missing backup fails closed, preserves all files | PASS | PASS | **PASS** |
| **10. Repeated Recovery** | Target already original -> idempotent clean no-op (0 mutations) | PASS | PASS | **PASS** |
| **11. Concurrent Lock Collision on Recover** | Exclusive lock prevents concurrent recovery race condition | PASS | PASS | **PASS** |
| **12. Locked Target on Recover** | Open file handle fails closed gracefully with quiescence error | PASS | PASS | **PASS** |
| **13. Unrecognized Target on Recover** | Unknown binary hash fails closed; leaves disk untouched | PASS | PASS | **PASS** |
| **14. Production Plan Execution** | Normal preflight plan creates valid journal and designated paths | PASS | PASS | **PASS** |
| **15. Explicit Mode-Aware Rollback** | Deployed candidate cleanly rolled back to original from recorded backup | PASS | PASS | **PASS** |
| **16. Repeated Rollback** | Target already original -> idempotent clean no-op (0 mutations) | PASS | PASS | **PASS** |
| **17. Missing Backup on Rollback** | Missing recorded backup fails closed; refuses historical fallback | PASS | PASS | **PASS** |
| **18. Unrelated Historical Backup** | Stray backup files in `bin/` strictly ignored; fails closed safely | PASS | PASS | **PASS** |
| **19. Stale Approved Plan** | Modified candidate hash after plan causes Apply to fail closed | PASS | PASS | **PASS** |
| **20. Existing Unfinished Transaction** | Journal in non-terminal state refuses overwrite by Plan/Apply | PASS | PASS | **PASS** |
| **21. Changed Target FileID** | Substituted target binary before swap causes Apply to fail closed | PASS | PASS | **PASS** |

**Rehearsal Verdict:** 100% PASS (21/21 in Windows PowerShell 5.1, 21/21 in PowerShell 7.5).

---

## 5. Active Preflight Plan

Execution of `scripts/deploy_ulvo_cli_safe.ps1 -Plan` generated durable transaction journal `docs/audit/deployment_journal_cli_presentation_20261108.json`:
- **Transaction ID:** `tx_20261108_f0caffd7`
- **Candidate Digest:** `310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4`
- **Installed Digest:** `ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b`
- **Designated Staging Path:** `E:\Workspace\Active\ULVO\bin\ulvo.exe.staging_tx_20261108_f0caffd7_310153`
- **Designated Backup Path:** `E:\Workspace\Active\ULVO\bin\ulvo.exe.bak_tx_20261108_f0caffd7_ae113bb2`
- **Quiescence Status:** Verified (0 active processes, exclusive handle open succeeded)
- **Transaction State:** `READY_FOR_OPERATOR_APPROVAL`
