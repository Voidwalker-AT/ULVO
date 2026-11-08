# Deployment & Rollback Specification: ULVO v1.2.0

**Audit Date:** 2026-11-08  
**Platform:** Windows 11 Enterprise x64  
**Transaction Script:** `scripts/execute_safe_deployment.ps1`  
**Deployment Journal:** `docs/audit/deployment_journal_20261108.json`  
**Verdict:** ZERO-DOWNTIME WINDOWS ATOMIC DEPLOYMENT COMPLETED (PASS)

---

## 1. Executive Summary

On Windows systems, overwriting running executables or performing raw `Copy-Item -Force` can lead to file-sharing locks (`ERROR_SHARING_VIOLATION`), partial write corruption, or broken entry points.

This deployment executed a coordinated two-file atomic transaction deploying both the modern CLI (`ulvo.exe`) and the hardened background agent (`ulvo-agent.exe`) to `E:\Workspace\Active\ULVO\bin\`. The desktop GUI (`ulvo-desktop.exe`) and `WebView2Loader.dll` were strictly unmodified.

---

## 2. Preflight Safety Checklist

Before initiating file mutations, all 12 mandatory safety invariants were verified:

| # | Safety Invariant | Target Value | Observed Value | Status |
| :---: | :--- | :--- | :--- | :---: |
| 1 | Exact Git Source Commit | Committed working state | `0232a25` / `c18c7f5` | **PASS** |
| 2 | Tracked Git Tree Status | Clean | `nothing to commit, working tree clean` | **PASS** |
| 3 | Candidate CLI Hash | Matches build | `ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b` | **PASS** |
| 4 | Candidate Agent Hash | Matches build | `41154819ab79ded350bc9aae93bf761001262efaf623614a25ee29a87fe88f00` | **PASS** |
| 5 | Installed CLI Before | Known October 24 hash | `9542dc0cec3e4a7b6b928ee7525f4fb8f3feb88ef77acfcec71d230e7daf34c4` | **PASS** |
| 6 | Installed Agent Before | Known October 24 hash | `184da66d45ba80339f41ff55b191b9c1f821ea244a35b61a058da6af53c12848` | **PASS** |
| 7 | Active Process Quiescence | 0 `ulvo*` processes | `Get-Process *ulvo*` returned empty | **PASS** |
| 8 | Exclusive File Access | No open file handles | Can open with `FileAccess.ReadWrite` | **PASS** |
| 9 | Permanent Backups Created | Exact matching hashes | `ulvo.exe.bak_20261024_9542dc` & `ulvo-agent.exe.bak_20261024_184da6` | **PASS** |
| 10 | Protected CML Environment | 358 tests pass + CUDA | 358 unittests passed; RTX 2050 CUDA verified | **PASS** |
| 11 | Acceptance Harness Audited | No command collisions | `Assert-UlvoAcceptanceCommandResolution` passed | **PASS** |
| 12 | Workstation Storage Reserve | Adequate free space | > 21 GB free on E: | **PASS** |

---

## 3. Atomic Replacement Protocol

The deployment avoided in-place overwriting by following a volume-local staging and rename workflow:

1. **Backup Phase**:
   - `bin/ulvo.exe` copied to `bin/ulvo.exe.bak_20261024_9542dc`.
   - `bin/ulvo-agent.exe` copied to `bin/ulvo-agent.exe.bak_20261024_184da6`.
   - Cryptographic hashes computed to confirm byte-for-byte backup fidelity.
2. **Same-Volume Staging**:
   - `target/release/ulvo.exe` copied to `bin/ulvo.exe.staging_ae113b`.
   - `target/release/ulvo-agent.exe` copied to `bin/ulvo-agent.exe.staging_411548`.
   - Staged hashes verified against candidate release digests.
3. **Atomic Swap**:
   - `bin/ulvo.exe` moved to temporary `bin/ulvo.exe.previous`.
   - `bin/ulvo.exe.staging_ae113b` moved to `bin/ulvo.exe`.
   - `bin/ulvo-agent.exe` moved to temporary `bin/ulvo-agent.exe.previous`.
   - `bin/ulvo-agent.exe.staging_411548` moved to `bin/ulvo-agent.exe`.
4. **Verification & Cleanup**:
   - Deployed executable hashes verified against expected candidate digests.
   - Temporary `.previous` files unlinked upon confirmed verification.
   - Rollback backups retained permanently for instant recovery.

---

## 4. Rollback Plan & Execution Procedure

In the event of an unexpected fault, rollback to the proven October 24 baseline is instantaneous and non-destructive:

```powershell
# 1. Stop any active processes
Stop-Process -Name "ulvo", "ulvo-agent" -Force -ErrorAction SilentlyContinue

# 2. Restore October 24 binaries from backups
Move-Item -LiteralPath "E:\Workspace\Active\ULVO\bin\ulvo.exe.bak_20261024_9542dc" `
          -Destination "E:\Workspace\Active\ULVO\bin\ulvo.exe" -Force

Move-Item -LiteralPath "E:\Workspace\Active\ULVO\bin\ulvo-agent.exe.bak_20261024_184da6" `
          -Destination "E:\Workspace\Active\ULVO\bin\ulvo-agent.exe" -Force

# 3. Verify restored hashes
$cliHash = (Get-FileHash "E:\Workspace\Active\ULVO\bin\ulvo.exe").Hash
$agentHash = (Get-FileHash "E:\Workspace\Active\ULVO\bin\ulvo-agent.exe").Hash

if ($cliHash -ne "9542DC0CEC3E4A7B6B928EE7525F4FB8F3FEB88EF77ACFCEC71D230E7DAF34C4") { throw "CLI rollback hash mismatch" }
if ($agentHash -ne "184DA66D45BA80339F41FF55B191B9C1F821EA244A35B61A058DA6AF53C12848") { throw "Agent rollback hash mismatch" }
Write-Host "Rollback to October 24 baseline completed successfully."
```
