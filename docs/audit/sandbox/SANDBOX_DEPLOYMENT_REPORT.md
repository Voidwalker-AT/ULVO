# ULVO CLI Sandbox Deployment & Verification Report

**Milestone:** Realistic Sandbox Deployment & Presentation Verification  
**Date:** 2026-11-08  
**Working Repository:** `E:\Workspace\Active\ULVO`  
**Sandbox Root:** `E:\Workspace\Active\ULVO\target\sandbox-cli-acceptance-20261108`  
**Deployment Tooling:** `scripts/deploy_ulvo_cli_safe.ps1` (Win32 `[System.IO.File]::Replace` / `ReplaceFileW`)  
**Target Candidate SHA-256:** `310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4`  
**Original Installed CLI SHA-256:** `ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b`  
**Installed Agent SHA-256:** `41154819ab79ded350bc9aae93bf761001262efaf623614a25ee29a87fe88f00`  
**Vault Binary SHA-256:** `aaec8149121809b329fce0249e1a9bba4e479496c6ba4f3f22d9f802769c7d2d`  

---

## 1. Executive Summary

This report documents the realistic, isolated sandbox deployment of the qualified ULVO CLI terminal presentation candidate on Volume `E:\`. In accordance with operator instructions, the production global installation (`E:\Workspace\Active\ULVO\bin\ulvo.exe`, `bin\ulvo-agent.exe`, and `vault\bin\ulvo.exe`) remained 100% untouched throughout all phases of testing.

The deployment script `scripts/deploy_ulvo_cli_safe.ps1` was executed against the isolated sandbox fixture under rigorous transaction control:
1. **Pilot Run & Automatic Rollback Verification:** Demonstrated automatic, safe rollback to original installed CLI when acceptance criteria were not satisfied.
2. **Clean Plan & Apply:** Deployed candidate `310153fc...` into sandbox target `bin\ulvo.exe`, verified post-swap cryptographic hash, executed installed acceptance harness, and achieved `ACCEPTED` transaction status.
3. **Application Testing & Visual Observation:** Executed 16 core commands, buffer width wrapping (60, 80, 100, 120 cols), NO_COLOR precedence, and JSON purity via the `Application Tester` subagent; captured 10 genuine desktop window screenshots across Windows PowerShell 5.1, PowerShell 7, and Windows Terminal.
4. **Idempotent Rollback:** Successfully restored the sandbox target to the original installed hash (`ae113bb2...`), verified candidate artifact preservation, and proved repeated rollback idempotency.

---

## 2. Sandbox Architecture & Isolation Guarantees

The sandbox environment was instantiated at `E:\Workspace\Active\ULVO\target\sandbox-cli-acceptance-20261108` on NTFS volume `E:\`:
- **Same-Volume Staging:** Candidate staging file and backup file were created on the same volume as the target (`E:\`), ensuring atomic Win32 `ReplaceFileW` operations without cross-volume copy hazards.
- **Config & Vault Isolation:**
  - `ULVO_CONFIG_ROOT` directed to `$sandboxDir\config` (`preferences.json`, `ulvo.toml`).
  - `ULVO_VAULT_ROOT` directed to `$sandboxDir\vault` (`registry\projects.json`, `registry\vault_registry.json`).
  - Fallback to production user data or global registry was explicitly blocked.
- **Agent Quiescence:** Zero agent daemons were spawned or copied into the sandbox (`Get-Process ulvo*` verified empty).
- **Independent Vault Binary:** Native FileId check confirmed vault binary independence (`0x00000000000000000081000000053d83` != target FileId).

---

## 3. Transaction Lineage & State Transitions

### 3.1 Transaction `tx_20261108_6897e069` (Pilot Failure & Safe Auto-Rollback)
- **Action:** Pilot deployment attempt.
- **Trigger:** Installed acceptance harness encountered missing project registry in initial bare sandbox.
- **Observed Behavior:** Target was instantly and atomically restored to original CLI (`ae113bb2...`).
- **Final Stage:** `AUTO_ROLLED_BACK_ACCEPTANCE_FAILED` (Status: `FAILED_ROLLED_BACK`).
- **Recovery Check:** Invoking `-Recover` confirmed target integrity and returned idempotent no-op.

### 3.2 Transaction `tx_20261108_f467cb58` (Production-Grade Deployment)
- **Preflight:** Validated candidate hash (`310153fc...`), target hash (`ae113bb2...`), vault independence, and process quiescence.
- **Staging:** Created `bin\ulvo.exe.staging_tx_20261108_f467cb58_310153`, verified native FileId and SHA-256.
- **Replace Intent:** Durably recorded `REPLACE_INTENT` prior to mutating filesystem.
- **Atomic Swap:** Executed `[System.IO.File]::Replace` (`ReplaceFileW`), creating backup `bin\ulvo.exe.bak_tx_20261108_f467cb58_ae113bb2`.
- **Cryptographic Swap Confirmed:** Post-replace target hash matched candidate hash (`310153fc...`).
- **Installed Acceptance:** 100% checks passed across PowerShell 5.1 and PowerShell 7.
- **Final Stage:** `ACCEPTED` (Status: `COMPLETED_ACCEPTED`).

### 3.3 Transaction Rollback (`tx_20261108_f467cb58`)
- **Action:** Operator-authorized rollback test.
- **Restoration:** Restored target to original hash (`ae113bb2...`).
- **Candidate Preservation:** Preserved candidate as `bin\ulvo.exe.rolled_back_candidate_tx_rb_85ab0c03`.
- **Final Stage:** `ROLLED_BACK` (Status: `ROLLED_BACK`).
- **Repeated Rollback:** Idempotent no-op confirmed.

---

## 4. Cryptographic Proof of Zero Live Mutation

At the conclusion of all sandbox deployment tests, all live workspace assets were independently audited:

| Binary Path | Role | Expected SHA-256 | Observed SHA-256 | Verification Status |
| :--- | :--- | :--- | :--- | :--- |
| `bin\ulvo.exe` | Live Installed CLI | `ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b` | `ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b` | **MATCH (UNTOUCHED)** |
| `bin\ulvo-agent.exe` | Live Installed Agent | `41154819ab79ded350bc9aae93bf761001262efaf623614a25ee29a87fe88f00` | `41154819ab79ded350bc9aae93bf761001262efaf623614a25ee29a87fe88f00` | **MATCH (UNTOUCHED)** |
| `vault\bin\ulvo.exe` | Workstation Vault CLI | `aaec8149121809b329fce0249e1a9bba4e479496c6ba4f3f22d9f802769c7d2d` | `aaec8149121809b329fce0249e1a9bba4e479496c6ba4f3f22d9f802769c7d2d` | **MATCH (UNTOUCHED)** |
| `target\release\ulvo.exe` | Qualified Candidate | `310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4` | `310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4` | **MATCH (UNTOUCHED)** |
| `docs\audit\deployment_journal_cli_presentation_20261108.json` | Production Journal | `tx_20261108_f0caffd7` (`READY_FOR_OPERATOR_APPROVAL`) | `tx_20261108_f0caffd7` (`READY_FOR_OPERATOR_APPROVAL`) | **MATCH (UNTOUCHED)** |

**Verdict:** Absolute isolation maintained. Zero unintended mutations performed on live installation.
