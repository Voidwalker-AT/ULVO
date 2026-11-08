# ULVO — Deployment Transaction Defect Correction & Production Recovery Safety Report

**Audit Date:** 2026-11-08  
**Component:** `crates/ulvo-cli` Deployment Tooling ([`scripts/deploy_ulvo_cli_safe.ps1`](file:///e:/Workspace/Active/ULVO/scripts/deploy_ulvo_cli_safe.ps1))  
**Working Branch:** `codex/powershell-terminal-rendering-ansi-unicode`  
**Durable Journal:** [`docs/audit/deployment_journal_cli_presentation_20261108.json`](file:///e:/Workspace/Active/ULVO/docs/audit/deployment_journal_cli_presentation_20261108.json)  
**Active Planned Transaction ID:** `tx_20261108_f0caffd7`  
**Installed Acceptance Harness:** [`scripts/verify_candidate_acceptance.ps1`](file:///e:/Workspace/Active/ULVO/scripts/verify_candidate_acceptance.ps1)  
**Execution Environments:** Windows PowerShell 5.1 & PowerShell 7.5  
**Deployment Status:** PREFLIGHT PLANNED (`tx_20261108_f0caffd7`) — ZERO BINARIES MUTATED — AWAITING OPERATOR APPROVAL  

---

## 1. Executive Summary

This report establishes the complete resolution and verification of all recovery-state authorization, staging-deletion ownership verification, and boundary-safety defects in the ULVO CLI deployment subsystem ([`scripts/deploy_ulvo_cli_safe.ps1`](file:///e:/Workspace/Active/ULVO/scripts/deploy_ulvo_cli_safe.ps1)).

All defects were resolved strictly within the deployment tooling layer without modifying or rebuilding the qualified Rust candidate binary (`target/release/ulvo.exe` at `310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4`).

A 26-scenario adversarial rehearsal suite was executed on volume `E:`, directly invoking the **actual production script** in isolated fixture environments. The suite tests all boundary conditions, state authorization rules, partial writes, file locking, tampered staging files, replaced native FileIDs, multi-linked hardlinks, reparse point (symlink/junction) attacks, path escapes, and journal-behind-filesystem states. The suite achieved 100% pass rates across both Windows PowerShell 5.1 (26/26 PASS) and PowerShell 7.5 (26/26 PASS).

The global installed CLI (`bin/ulvo.exe`), background agent (`bin/ulvo-agent.exe`), and vault binary (`vault/bin/ulvo.exe`) remain **100% untouched**.

---

## 2. Core Safety Architecture & Defect Corrections

### 1. Separation of Recovery from Intentional Rollback
- **Problem:** Previous implementations allowed `-Recover` to process any state where candidate and backup hashes were present, creating a risk where an accepted production deployment could be unintentionally rolled back by running `-Recover`. Similarly, `-Rollback` did not enforce that the transaction was accepted before permitting restoration.
- **Minimal Explicit State Allowlist:**
  - **`-Recover` Allowlist:** Operates strictly on recognized in-flight / interrupted / failed deployment states:
    `STAGING`, `STAGING_FAILED`, `STAGED`, `REPLACE_INTENT`, `REPLACE_FAILED`, `POST_VERIFY_FAILED`, `BACKUP_VERIFY_FAILED`, `REPLACED_HASH_VERIFIED_ACCEPTANCE_PENDING`, `ACCEPTANCE_FAILED`, `IN_PROGRESS`.
  - **`-Recover` Strict Rejections:**
    - Refuses `ACCEPTED`: `"Recovery abort: Transaction '$txId' is in state 'ACCEPTED'. Recovery operates only on interrupted or failed transactions... Use -Rollback for intentional restoration."`
    - Refuses `PLANNED`: `"Recovery abort: Transaction '$txId' is in state 'PLANNED'... not planned pre-deployment states."`
    - Refuses `ROLLED_BACK`: `"Transaction has already undergone intentional rollback."`
    - Refuses `RECOVERY_BLOCKED`: `"Previous recovery was blocked to protect filesystem integrity. Manual operator intervention is required."`
    - Refuses any unknown or contradictory journal state.
  - **`-Recover` Idempotency:** For verified terminal recovery states (`RECOVERED_ORIGINAL_INTACT`, `INTERRUPTED_RECOVERED_TO_ORIGINAL`, `AUTO_ROLLED_BACK_ACCEPTANCE_FAILED`), repeated recovery is an idempotent no-op when the target hash matches the original.
  - **`-Rollback` Allowlist:** Operates strictly on `ACCEPTED` (and `ROLLED_BACK` for idempotency). A matching candidate hash and backup hash do **not** independently authorize rollback; the transaction journal must explicitly authorize it. Refuses `PLANNED` or any non-accepted state.

### 2. Hardened Staging Deletion Verification (`Test-ValidStagingForDeletion` & `Remove-VerifiedStagingFile`)
- **Problem:** Deleting staging files based on candidate SHA-256 alone is insufficient proof of transaction ownership, as external files or multi-linked entries could match the candidate hash.
- **Production Hardening (8 Verification Gates):**
  1. **Canonical Path Boundary Check:** Ensures path is strictly contained within canonical `bin/` directory; rejects directory traversal (`..`, drive escapes, UNC paths).
  2. **Filename Strict Pattern Match:** Requires filename to match `ulvo.exe.staging_${TxId}_310153`.
  3. **Reparse Point Protection:** Checks `($item.Attributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0` and rejects NTFS junctions (`mklink /J`) and symbolic links. Never follows or deletes reparse targets.
  4. **Directory Masquerading Rejection:** Blocks directories pretending to be staging files.
  5. **Recorded Native FileID Requirement:** For states where staging completed (`STAGED`, `REPLACE_INTENT`, `REPLACE_FAILED`, etc.), requires `staging_identity.FileId` to be recorded in the journal. Missing FileID causes deletion to be refused.
  6. **Native NTFS FileID Verification:** Compares the 128-bit NTFS `FileId` via `Get-NativeFileIdentity` and blocks deletion if the inode/file ID was substituted.
  7. **Unambiguous Single Hardlink Inspection:** Runs `fsutil hardlink list` with exit-code and output parsing. Strictly requires an unambiguous single link (`Count -eq 1`). Rejects multi-linked files, permission errors, and unknown inspection outputs.
  8. **Cryptographic SHA-256 Match:** Calculates SHA-256 and requires an exact match with the candidate digest (`310153fc...`).
  9. **Immediate Pre-Deletion Revalidation (`Remove-VerifiedStagingFile`):** Immediately before calling `Remove-Item -Force`, re-probes reparse attributes, native FileID, and SHA-256 to prevent race conditions or last-millisecond file swaps.
  10. **Preserve on Discrepancy:** On any validation failure, deletion is strictly aborted, journal stage transitions to `RECOVERY_BLOCKED`, status is set to `MANUAL_INTERVENTION_REQUIRED`, and all evidence is preserved on disk.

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

## 4. 26-Scenario Adversarial Production Rehearsal Suite Results

The rehearsal suite runs on volume `E:` in `target\rehearsal_safe_deploy_suite`, exercising the **actual production script** via child process invocation with `-Root` and `-JournalPath`:

| # | Adversarial Scenario | Condition Tested | PS 5.1 | PS 7.5 | Verdict |
|:---:|:---|:---|:---:|:---:|:---:|
| 1 | **Valid Staging Cleanup** | Production `-Recover` validates and unlinks clean staging file | PASS | PASS | **PASS** |
| 2 | **Modified Staging Bytes** | Corrupted staging bytes refuse deletion; preserved on disk; `RECOVERY_BLOCKED` | PASS | PASS | **PASS** |
| 3 | **Replaced Staging FileID** | Inode substitution blocked by FileId mismatch; staging preserved | PASS | PASS | **PASS** |
| 4 | **Reparse Point Substitution** | Staging junction/symlink refused deletion; reparse target untouched | PASS | PASS | **PASS** |
| 5 | **Canonical Boundary Escape** | Tampered journal staging path outside `bin/` refused | PASS | PASS | **PASS** |
| 6 | **Interrupted REPLACE_INTENT (Before Swap)** | Target original, unlinks staging, target intact, `RECOVERED_ORIGINAL_INTACT` | PASS | PASS | **PASS** |
| 7 | **Interrupted REPLACE_INTENT (After Swap)** | Target candidate, swaps backup back to target, `INTERRUPTED_RECOVERED_TO_ORIGINAL` | PASS | PASS | **PASS** |
| 8 | **Restored Candidate Tampered Staging** | Candidate restored to original from backup, but tampered staging preserved | PASS | PASS | **PASS** |
| 9 | **Missing Backup on Recover** | Candidate target with missing backup fails closed, preserves all files | PASS | PASS | **PASS** |
| 10 | **Repeated Recovery** | Target already original -> idempotent clean no-op (0 mutations) | PASS | PASS | **PASS** |
| 11 | **Concurrent Lock Collision on Recover** | Exclusive lock prevents concurrent recovery race condition | PASS | PASS | **PASS** |
| 12 | **Locked Target on Recover** | Open file handle fails closed gracefully with quiescence error | PASS | PASS | **PASS** |
| 13 | **Unrecognized Target on Recover** | Unknown binary hash fails closed; leaves disk untouched | PASS | PASS | **PASS** |
| 14 | **Production Plan Execution** | Normal preflight plan creates valid journal and designated paths | PASS | PASS | **PASS** |
| 15 | **Explicit Mode-Aware Rollback** | Deployed candidate cleanly rolled back to original from recorded backup | PASS | PASS | **PASS** |
| 16 | **Repeated Rollback** | Target already original -> idempotent clean no-op (0 mutations) | PASS | PASS | **PASS** |
| 17 | **Missing Backup on Rollback** | Missing recorded backup fails closed; refuses historical fallback | PASS | PASS | **PASS** |
| 18 | **Unrelated Historical Backup** | Stray backup files in `bin/` strictly ignored; fails closed safely | PASS | PASS | **PASS** |
| 19 | **Stale Approved Plan** | Modified candidate hash after plan causes Apply to fail closed | PASS | PASS | **PASS** |
| 20 | **Existing Unfinished Transaction** | Journal in non-terminal state refuses overwrite by Plan/Apply | PASS | PASS | **PASS** |
| 21 | **Changed Target FileID** | Substituted target binary before swap causes Apply to fail closed | PASS | PASS | **PASS** |
| 22 | **Recover on ACCEPTED Refused** | `-Recover` on `ACCEPTED` deployment strictly refused; target untouched | PASS | PASS | **PASS** |
| 23 | **Rollback on PLANNED Refused** | `-Rollback` on `PLANNED` transaction strictly refused; target untouched | PASS | PASS | **PASS** |
| 24 | **Recover on Unknown State Refused** | `-Recover` on unknown/corrupted journal state fails closed | PASS | PASS | **PASS** |
| 25 | **Missing Staging Identity Refused** | Missing recorded `FileId` on completed staging refuses deletion | PASS | PASS | **PASS** |
| 26 | **Multi-Link Staging Refused** | Multiple hardlinks on staging file detected via `fsutil`; deletion refused | PASS | PASS | **PASS** |

**Rehearsal Verdict:** 100% PASS (26/26 in Windows PowerShell 5.1, 26/26 in PowerShell 7.5).

---

## 5. Active Preflight Plan Preserved

The active production deployment plan in `docs/audit/deployment_journal_cli_presentation_20261108.json` has been preserved without unnecessary regeneration:
- **Transaction ID:** `tx_20261108_f0caffd7`
- **Candidate Digest:** `310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4`
- **Installed Digest:** `ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b`
- **Designated Staging Path:** `E:\Workspace\Active\ULVO\bin\ulvo.exe.staging_tx_20261108_f0caffd7_310153`
- **Designated Backup Path:** `E:\Workspace\Active\ULVO\bin\ulvo.exe.bak_tx_20261108_f0caffd7_ae113bb2`
- **Quiescence Status:** Verified (0 active processes, exclusive handle open succeeded)
- **Transaction State:** `READY_FOR_OPERATOR_APPROVAL`
