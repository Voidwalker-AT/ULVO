# ULVO — Deployment Transaction Defect Correction & Safety Verification Report

**Audit Date:** 2026-11-08  
**Component:** `crates/ulvo-cli` Deployment Tooling (`scripts/deploy_ulvo_cli_safe.ps1`)  
**Source Commit:** `ec3765f1e8ad283f0cb45e672cf16bf47ec66615`  
**Durable Journal:** `docs/audit/deployment_journal_cli_presentation_20261108.json`  
**Installed Acceptance Harness:** `scripts/verify_candidate_acceptance.ps1`  
**Execution Environments:** Windows PowerShell 5.1 & PowerShell 7.5  
**Deployment Status:** PREFLIGHT PLANNED (`tx_20261108_e9bc0a99`) — ZERO BINARIES MUTATED — AWAITING OPERATOR APPROVAL  

---

## 1. Executive Summary

This engineering audit details the root cause analysis, architecture redesign, and verification of four demonstrated defects in the ULVO CLI safe deployment transaction tooling (`scripts/deploy_ulvo_cli_safe.ps1`).

All defects have been completely resolved without modifying or rebuilding the qualified Rust candidate binary (`target/release/ulvo.exe` at `310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4`).

A 10-scenario isolated rehearsal suite was implemented on volume `E:` and executed across both Windows PowerShell 5.1 and PowerShell 7, achieving 100% pass rates across all failure modes, recovery paths, lock contention, and rollback scenarios. Preflight planning was completed under exclusive transaction lock, generating durable journal entry `tx_20261108_e9bc0a99` in state `READY_FOR_OPERATOR_APPROVAL`.

The global installed CLI (`bin/ulvo.exe`), background agent (`bin/ulvo-agent.exe`), and vault binary (`vault/bin/ulvo.exe`) remain completely untouched.

---

## 2. Four Demonstrated Defects & Architectural Resolutions

### Defect 1: Rollback Unreachable After Successful Deployment
* **Observed Flaw:** The prior implementation applied a rigid common preflight assertion requiring `targetHash == ExpectedInstalledCliHash` (`ae113bb2...`) for all invocation modes. Once `-Apply` succeeded, `bin/ulvo.exe` held candidate hash `310153fc...`. Running `-Rollback` crashed in common preflight before reaching rollback logic.
* **Resolution:** Implemented **mode-aware preflight validation**:
  - `Plan` & `Apply`: Strictly require `targetHash == ExpectedInstalledCliHash` (`ae113bb2...`). If already at candidate hash, `-Apply` refuses to clobber.
  - `Rollback`: Accepts target at `ExpectedCandHash` (`310153fc...`) and restores from the persisted transaction backup. If target is already at `ExpectedInstalledCliHash` (`ae113bb2...`), it executes as an idempotent no-op with 0 mutations.
  - `Recover`: Evaluates the persisted transaction stage to determine safe recovery paths.
  - Any unrecognized hash fails closed immediately.

### Defect 2: Non-Atomic Journal Updates & Reconstructed Transaction State
* **Observed Flaw:** Journals were written via standard PowerShell `Set-Content`, which truncates files non-atomically and exposes transactions to corruption on interruption. Furthermore, `-Apply` reconstructed transaction state from scratch, ignoring existing planned transactions.
* **Resolution:**
  - Implemented `Write-AtomicJsonFile`: Writes JSON to `$JournalPath.tmp_<guid>`, calls `$fs.Flush($true)` for durable disk synchronization, and executes Win32 atomic replacement via `[System.IO.File]::Replace`.
  - Implemented an exclusive filesystem lock file (`$JournalPath.lock` held open with `FileShare.None`) protecting the entire execution lifecycle.
  - Generates unique transaction IDs (`tx_20261108_<guid8>`) bound to persisted state.
  - Implemented explicit interrupted-transaction recovery mode (`-Recover`).

### Defect 3: Premature `SUCCESS` Recording Without Installed Acceptance Verification
* **Observed Flaw:** The prior tool marked status as `SUCCESS` immediately after `File.Replace`, prior to verifying that the newly deployed executable actually functioned in the installed environment. Furthermore, parsing agent status JSON was conflated with authenticated lifecycle compatibility.
* **Resolution:**
  - Introduced the intermediate durable state `REPLACED_HASH_VERIFIED_ACCEPTANCE_PENDING`.
  - Executes the independently validated installed acceptance test suite (`scripts/verify_candidate_acceptance.ps1`) directly against the newly deployed binary (`bin/ulvo.exe`).
  - Marks `stage = "ACCEPTED"`, `status = "SUCCESS"` **only after 100% of acceptance checks pass**.
  - If acceptance fails: evaluates process and handle quiescence. If quiescent, executes safe automatic rollback restoring original binary (`ae113bb2...`) and records `AUTO_ROLLED_BACK_ACCEPTANCE_FAILED`. If non-quiescent, records `RECOVERY_BLOCKED`, preserves all backup and staging artifacts, and refuses unsafe operations.
  - Documents that `ulvo-agent.exe` is untouched and compatible via identical protocol-2 schema; no unwarranted claim of live authenticated daemon lifecycle activation is made.

### Defect 4: Fixed Staging Paths Deleted When Present
* **Observed Flaw:** Hardcoded staging path `bin/ulvo.exe.staging_310153` was unconditionally deleted if present (`Remove-Item -Force`), potentially clobbering concurrent or uncoordinated deployment artifacts.
* **Resolution:**
  - Bound all temporary and backup paths to the unique transaction ID:
    - Staging: `bin/ulvo.exe.staging_${txId}_310153`
    - Backup: `bin/ulvo.exe.bak_${txId}_ae113bb2`
    - Recovery Staging: `bin/ulvo.exe.recovery_staging_${txId}`
  - Preflight strictly checks for pre-existing files at these designated paths and **refuses to proceed** if unexpected files exist.

---

## 3. Cryptographic Invariants & Baseline Status

All binary identities have been re-verified on disk:

| Component | Filesystem Path | Expected SHA-256 Digest | Observed SHA-256 Digest | Status |
|:---|:---|:---|:---|:---:|
| **Candidate CLI** | `target\release\ulvo.exe` | `310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4` | `310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4` | **QUALIFIED CANDIDATE** |
| **Installed CLI** | `bin\ulvo.exe` | `ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b` | `ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b` | **UNTOUCHED ORIGINAL** |
| **Installed Agent**| `bin\ulvo-agent.exe` | `41154819ab79ded350bc9aae93bf761001262efaf623614a25ee29a87fe88f00` | `41154819ab79ded350bc9aae93bf761001262efaf623614a25ee29a87fe88f00` | **UNTOUCHED COMPATIBLE**|
| **Vault Binary** | `vault\bin\ulvo.exe` | N/A (Independent Resource) | `aaec8149121809b329fce0249e1a9bba4e479496c6ba4f3f22d9f802769c7d2d` | **UNTOUCHED INDEPENDENT**|

NTFS File Identities confirm independence:
- `bin\ulvo.exe`: FileID `0x00000000000000000018000000050af7`
- `bin\ulvo-agent.exe`: FileID `0x00000000000000000016000000050af9`
- `vault\bin\ulvo.exe`: FileID `0x00000000000000000a10000000057912` (different FileID, independent, untouched)

---

## 4. 10-Scenario Rehearsal Suite Results

The rehearsal suite runs in an isolated sandbox directory (`target/rehearsal_safe_deploy_suite`) on volume `E:`, using actual binary payloads to exercise filesystem semantics, Win32 atomic replacements, and error handlers.

### 4.1 Rehearsal Matrix

| Scenario | Objective | Observed Result | Status |
|:---|:---|:---|:---:|
| **1. Normal Deployment** | Full flow: Stage -> Replace -> Verified Pending -> Acceptance -> Accepted | Target updated to candidate hash; backup preserved; staging consumed; journal in `SUCCESS` | **PASS** |
| **2. Acceptance Failure** | Replaced target fails acceptance -> tests quiescence -> auto-rolls back to backup | Target cleanly restored to original hash `ae113bb2...`; journal in `AUTO_ROLLED_BACK_ACCEPTANCE_FAILED` | **PASS** |
| **3. Interruption Before Replace** | Crashed during `STAGED` -> `-Recover` cleans staging | Staging file safely unlinked; original target untouched; journal in `RECOVERED_ORIGINAL_INTACT` | **PASS** |
| **4. Interruption After Replace** | Crashed in `REPLACED_HASH_VERIFIED_ACCEPTANCE_PENDING` -> `-Recover` restores | Backup swapped back to target; original hash restored; journal in `ROLLED_BACK_TO_ORIGINAL` | **PASS** |
| **5. Explicit Rollback** | Target is deployed candidate -> `-Rollback` restores from persisted backup | Target restored to original hash; candidate preserved as artifact; journal in `SUCCESS_ROLLED_BACK` | **PASS** |
| **6. Repeated Rollback** | Target is already original -> `-Rollback` executes | Idempotent no-op detected; 0 file mutations performed; success returned | **PASS** |
| **7. Tampered Target Hash** | Target file corrupted with unknown bytes | Preflight rejects unrecognized hash; fails closed before touching files | **PASS** |
| **8. Corrupted Journal** | Journal contains malformed JSON | `Read-JsonFile` catches parse error safely without unhandled crashes | **PASS** |
| **9. Concurrent Invocation** | Second process attempts deployment while lock is held | `Acquire-ExclusiveLock` immediately fails closed with lock collision error | **PASS** |
| **10. Locked Executable** | Executable held open by another process during quiescence probe | `Test-ProcessAndHandleQuiescence` detects sharing violation and aborts gracefully without force-kill | **PASS** |

### 4.2 Cross-Shell Verification
- **Windows PowerShell 5.1:** 10/10 Scenarios **PASS**
- **PowerShell 7.5:** 10/10 Scenarios **PASS**
- *.NET Framework Interoperability Fix:* Identified that .NET Framework 4.8 (PowerShell 5.1) requires a non-null `destinationBackupFileName` string argument in `[System.IO.File]::Replace`. Updated `Write-AtomicJsonFile` and recovery routines to supply explicit temporary backup paths, guaranteeing 100% cross-platform compatibility.

---

## 5. Preflight Plan Execution (`-Plan`)

Execution of `scripts/deploy_ulvo_cli_safe.ps1 -Plan` generated durable transaction journal `docs/audit/deployment_journal_cli_presentation_20261108.json`:
- **Transaction ID:** `tx_20261108_e9bc0a99`
- **Candidate Digest:** `310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4`
- **Installed Digest:** `ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b`
- **Designated Staging Path:** `E:\Workspace\Active\ULVO\bin\ulvo.exe.staging_tx_20261108_e9bc0a99_310153`
- **Designated Backup Path:** `E:\Workspace\Active\ULVO\bin\ulvo.exe.bak_tx_20261108_e9bc0a99_ae113bb2`
- **Quiescence Status:** Verified (0 active processes, exclusive handle open succeeded)
- **Transaction State:** `READY_FOR_OPERATOR_APPROVAL`

---

## 6. Zero Unapproved Mutation Guarantee

As required by team governance rules and the mission mandate:
1. Candidate Rust code was **NOT** modified or rebuilt.
2. The installed CLI binary (`bin/ulvo.exe`) has **NOT** been replaced.
3. The installed agent binary (`bin/ulvo-agent.exe`) has **NOT** been replaced or killed.
4. The vault binary (`vault/bin/ulvo.exe`) has **NOT** been touched.
5. All operations are halted in `READY_FOR_OPERATOR_APPROVAL` pending explicit operator sign-off.
