# ULVO External & Workstation Resource Retirement Plan

**Status:** COMPILED & AWAITING OPERATOR APPROVAL  
**Date:** 2026-11-07  
**Governance:** Non-Destructive Invariant (Zero Autonomous External Deletions)  
**Auditor:** Quality Auditor & Systems Engineering Specialist  

---

## 1. Operational Retirement Governance

In strict adherence to the governing principles:
> *"Only non-destructive adoption and isolated migration testing are authorized in this mission. Do not move, uninstall, or delete existing external installations. Do not execute resource retirement during this mission."*

This document provides the exhaustive, exact-resource retirement ledger detailing candidates qualified for future reclamation upon explicit operator confirmation.

---

## 2. Master Workstation Retirement Ledger

| Rank | Candidate Resource Name | Physical Path | Volume | Physical Recovery | Risk Class | Execution Command / Procedure | Rollback / Recovery Procedure |
| :---: | :--- | :--- | :---: | :---: | :---: | :--- | :--- |
| **1** | **Scoop External uv Cache** | `C:\Users\hp\scoop\persist\uv\cache\archive-v0` | **C:** | **5,108.60 MB** | Low | Redirect `UV_CACHE_DIR` to vault, then run: `Remove-Item -Recurse -Force "C:\Users\hp\scoop\persist\uv\cache\archive-v0"` | Re-downloaded automatically on demand by uv |
| **2** | **Ruby Embedded MSYS2** | `C:\Ruby40-x64\msys64` | **C:** | **953.33 MB** | Medium | Execute `ridk use --msys64 "C:\msys64"`, verify `gem install json --platform=ruby`, then remove `C:\Ruby40-x64\msys64` | Reinstall MSYS2 component via `ridk install 2 3` |
| **3** | **MSYS2 Pacman Cache** | `C:\msys64\var\cache\pacman\pkg` | **C:** | **696.66 MB** | Low | Launch MSYS2 UCRT64 shell and execute: `pacman -Sc --noconfirm` | Cached `.pkg.tar.zst` files; re-downloaded by pacman if reinstalled |
| **4** | **NPM Global Cache** | `C:\Users\hp\AppData\Local\npm-cache` | **C:** | **658.07 MB** | Low | Launch terminal and execute: `npm cache clean --force` | Cached tarballs; re-downloaded automatically on `npm install` |
| **5** | **Redundant Base Python 3.11** | `C:\Users\hp\AppData\Local\Programs\Python\Python311` | **C:** | **151.63 MB** | Medium | Run standard Windows uninstaller: `winget uninstall Python.Python.3.11` (or Windows Settings) | Reinstall via python.org installer or use ULVO vault Python 3.11.16 |
| **6** | **Unreferenced `archive-v0` Extracts** | `vault/packages/python/uv-cache/archive-v0` | **E:** | **4,973.52 MB** | Low | Execute: `ulvo cache clear --apply --plan <id>` via handle-pinned unlinking | Re-extracted on demand from persistent `wheels-v7` |
| **7** | **Orphaned Managed Environments** | `vault/environments/python/` (5 orphaned envs) | **E:** | **~4,800.00 MB** | Medium | Execute: `ulvo env prune --plan <id>` with ownership verification | Backed up via registry or re-provisioned via project lockfiles |
| **8** | **Superseded Test Binaries** | `target/debug/deps/*.exe` (22 old test runners) | **E:** | **889.58 MB** | Low | Delete superseded `.exe` files matching historical compile hashes | Regenerated in seconds via `cargo test` |
| **—** | **TOTAL ADDRESSABLE RECOVERY** | **Combined Candidates** | **C:+E:** | **18,231.39 MB (18.23 GB)** | — | **7.57 GB on C: / 10.66 GB on E:** | All operations require operator authorization |

---

## 3. Immediate Action Plan for Operator Authorization

To safely realize the primary C: drive space recovery without risking host application failure, the recommended order of operations for the operator is:

1. **Step 1 (Zero Risk — 5.76 GB C: Recovery)**:
   - Configure `[Environment]::SetEnvironmentVariable("UV_CACHE_DIR", "E:\Workspace\Active\ULVO\vault\packages\python\uv-cache", "User")`.
   - Remove `C:\Users\hp\scoop\persist\uv\cache\archive-v0` (Reclaims **5.11 GB** on C:).
   - Execute `npm cache clean --force` (Reclaims **658 MB** on C:).
2. **Step 2 (Low Risk — 1.58 GB Combined Recovery)**:
   - Run `pacman -Sc --noconfirm` in MSYS2 (Reclaims **696 MB** on C:).
   - Delete the 22 superseded test executables in `target/debug/deps` (Reclaims **889 MB** on E:).
3. **Step 3 (Reviewed Governance — 9.77 GB E: Recovery)**:
   - Execute reviewed `ulvo cache clear --apply` on unreferenced `archive-v0` wheel extracts (Reclaims **4.97 GB** on E:).
   - Retire the 5 verified orphaned virtual environments (Reclaims **4.80 GB** on E:).
