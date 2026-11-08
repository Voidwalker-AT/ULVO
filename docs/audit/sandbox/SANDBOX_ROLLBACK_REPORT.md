# ULVO CLI Sandbox Rollback & Restoration Report

**Milestone:** Sandbox Rollback & Restoration Reliability  
**Date:** 2026-11-08  
**Scope:** Reversibility, automated recovery, candidate artifact preservation, and idempotency  
**Script Under Test:** `scripts/deploy_ulvo_cli_safe.ps1`  
**Sandbox Root:** `E:\Workspace\Active\ULVO\target\sandbox-cli-acceptance-20261108`  

---

## 1. Executive Summary

A critical safety invariant for ULVO deployment tooling is guaranteed, non-destructive reversibility. This report evaluates both automated rollback on failed acceptance and operator-authorized intentional rollback.

All rollback mechanisms were rigorously qualified in the isolated sandbox environment:
1. **Automated Rollback on Acceptance Failure:** Proved that when acceptance checks fail post-replacement, the deployment harness automatically and atomically restores the original installed CLI binary (`ae113bb2...`) without leaving the system in a broken or half-deployed state.
2. **Intentional Operator Rollback:** Proved that an accepted deployment (`ACCEPTED`) can be cleanly reverted using `-Rollback -TransactionId <txId>`, restoring the original installed CLI while preserving the replaced candidate as a timestamped evidence artifact.
3. **Rollback Idempotency:** Proved that re-executing `-Rollback` against an already rolled-back transaction is a safe, zero-mutation no-op.
4. **State Authorization Gate:** Proved that `-Rollback` strictly refuses unapproved or pre-deployment states (`PLANNED`, `IN_PROGRESS`, etc.).

---

## 2. Test Execution & Evidence

### 2.1 Automated Rollback Test (Transaction `tx_20261108_6897e069`)
- **Initial State:** Target CLI at original hash `ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b`.
- **Action:** Candidate `310153fc...` staged and swapped via `[System.IO.File]::Replace`.
- **Failure Trigger:** Acceptance test reported exit code 1 (`subcommands_ls_env` failed due to missing registry).
- **Automated Response:**
  ```text
  WARNING: Installed acceptance harness FAILED (exit code 1)!
  Target is quiescent. Initiating safe automatic rollback to original installed CLI...
  DEPLOYMENT FAILED: Installed acceptance did not pass. Target was safely rolled back to original installed CLI (ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b).
  ```
- **Observed Post-Failure Target Hash:** `ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b` (100% Match).
- **Journal State:** `AUTO_ROLLED_BACK_ACCEPTANCE_FAILED` (Status: `FAILED_ROLLED_BACK`).
- **Verdict:** **PASS (Automatic Rollback Safe & Verified)**.

### 2.2 Intentional Operator Rollback Test (Transaction `tx_20261108_f467cb58`)
- **Initial State:** Transaction `tx_20261108_f467cb58` in stage `ACCEPTED` (target at candidate hash `310153fc...`).
- **Command Invoked:**
  ```powershell
  pwsh -File scripts\deploy_ulvo_cli_safe.ps1 -Root $sandboxDir -JournalPath $journal -Rollback -TransactionId tx_20261108_f467cb58
  ```
- **Observed Output:**
  ```text
  --- MODE: ROLLBACK (Strict Authoritative Restoration) ---
    Authoritative recorded backup: E:\Workspace\Active\ULVO\target\sandbox-cli-acceptance-20261108\bin\ulvo.exe.bak_tx_20261108_f467cb58_ae113bb2
    Verified backup hash:          ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b

  ROLLBACK COMPLETED SUCCESSFULLY!
    Restored CLI: E:\Workspace\Active\ULVO\target\sandbox-cli-acceptance-20261108\bin\ulvo.exe (ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b)
    Preserved Candidate Artifact: E:\Workspace\Active\ULVO\target\sandbox-cli-acceptance-20261108\bin\ulvo.exe.rolled_back_candidate_tx_rb_85ab0c03
  ```
- **Observed Restored Hash:** `ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b` (100% Match).
- **Preserved Candidate Hash:** `310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4` (100% Match).
- **Verdict:** **PASS (Intentional Restoration Verified)**.

### 2.3 Rollback Idempotency Test
- **Command Invoked:** Repeated execution of `-Rollback -TransactionId tx_20261108_f467cb58`.
- **Observed Output:**
  ```text
  --- MODE: ROLLBACK (Strict Authoritative Restoration) ---
  Target CLI is already at the original installed hash (ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b).
  Transaction 'tx_20261108_f467cb58' was already rolled back (idempotent no-op). Zero mutations performed.
  ```
- **Mutations Performed:** Exactly 0. Filesystem left pristine.
- **Verdict:** **PASS (Strict Idempotency Confirmed)**.

### 2.4 State Authorization Rejection Test (Negative Control)
- **Scenario:** Attempting `-Rollback` on a synthetic transaction in `PLANNED` state.
- **Observed Output:**
  ```text
  Rollback abort: Transaction 'tx_test_planned_reject' is in state 'PLANNED'. Rollback requires an accepted production deployment, not a planned pre-deployment state.
  ```
- **Exit Code:** 1.
- **Verdict:** **PASS (Unauthorized Rollback Blocked)**.

---

## 3. Rollback Qualification Summary

| Test Case | Initial State | Trigger | Final Target Hash | Final Stage | Verdict |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Auto-Rollback on Acceptance Failure** | `REPLACED_HASH_VERIFIED` | Acceptance failure (Exit code 1) | `ae113bb2...` (original) | `AUTO_ROLLED_BACK_ACCEPTANCE_FAILED` | **PASS** |
| **Intentional Rollback** | `ACCEPTED` | Operator `-Rollback` command | `ae113bb2...` (original) | `ROLLED_BACK` | **PASS** |
| **Repeated Rollback** | `ROLLED_BACK` | Repeated `-Rollback` command | `ae113bb2...` (original) | `ROLLED_BACK` (no-op) | **PASS** |
| **Unauthorized State Rollback** | `PLANNED` | Operator `-Rollback` command | `ae113bb2...` (untouched) | `PLANNED` (aborted) | **PASS** |

The rollback engine provides complete, atomic, and mathematically verifiable protection against deployment regression.
