# ULVO — Operator Retirement Approvals & Remaining Storage Opportunities

**Execution Date:** 2026-11-07  
**Host Platform:** Windows 10.0.26300 (x86_64)  
**Status:** **AWAITING OPERATOR CONFIRMATION**

In accordance with rule invariant 3 (*Human Operator Gate*), high-risk operations, legacy environment deletions, and duplicate runtime unlinking require explicit operator confirmation before execution.

The following candidate items have been thoroughly audited, verified, and isolated for operator approval.

---

## 1. Pending Retirement Candidates

### Candidate 1: Embedded Ruby MSYS2 Toolchain (`C:\Ruby40-x64\msys64`)
- **Location:** `C:\Ruby40-x64\msys64`
- **Current Footprint:** 25,306 files, 953.33 MB physical.
- **Audit Findings:** Standalone MSYS2 (`C:\msys64`) is already installed and fully operational. Ruby 4.0.1's runtime fallback was tested and confirmed capable of compiling native C extensions via `C:\msys64` (`test_ext2.so` compiled and linked cleanly).
- **Potential Risk:** Bundled GCC is version 15.2.0 (Rev9), whereas standalone GCC is 14.2.0 (Rev3).
- **Recommended Action (Choose One):**
  - **Option A (NTFS Junction - Recommended):** Replace `C:\Ruby40-x64\msys64` with a junction pointing to `C:\msys64`.
    ```cmd
    rmdir /s /q "C:\Ruby40-x64\msys64"
    mklink /J "C:\Ruby40-x64\msys64" "C:\msys64"
    ```
    *Reclaims: ~953 MB on C: while maintaining 100% path compatibility.*
  - **Option B (Retain):** Keep `C:\Ruby40-x64\msys64` intact as-is.

---

### Candidate 2: Orphaned Vault Python Environments (~4.80 GB)
- **Location:** `E:\Workspace\Active\ULVO\vault\environments\python\`
- **Audited Environments:**
  1. `env_astrarun_anti_1814ec4bfeff` (6,339 files, 728.99 MB) — superseded test run
  2. `env_astrarun_anti_5e13532fa951` (5,001 files, 683.39 MB) — superseded test run
  3. `env_astrarun_anti_c07fadbcb0d1` (5,253 files, 686.45 MB) — superseded test run
  4. `env_astrarun_anti_e65c81f8b247` (6,209 files, 714.65 MB) — superseded test run
  5. `env_exp1_3c4cf256dae1` through `env_exp5_d1ed494240e1` (ephemeral benchmark environments)
  6. `env_vgg_resnet_exp_690d032b479f` (historical completed experiment)
- **Protected Environment (DO NOT DELETE):**
  - `env_crossmodallab_260321b07610` (23,767 files, 4,851.17 MB) — ACTIVE & PROTECTED
- **Reclamation Method:**
  ```powershell
  # Operator authorization required before unlinking:
  Remove-Item -Path "E:\Workspace\Active\ULVO\vault\environments\python\env_astrarun_anti_*" -Recurse -Force
  ```
- **Estimated Reclaimed Storage on E:** ~2.81 GB unique / unreferenced physical bytes.

---

### Candidate 3: Unreferenced Vault uv Archive-v0 Extracts (~4.97 GB)
- **Location:** `E:\Workspace\Active\ULVO\vault\packages\python\uv-cache\archive-v0`
- **Current Footprint:** 131,778 files, 16,673.31 MB.
- **Audit Findings:** Approximately 4.97 GB of extracted package archives within `archive-v0` have `nNumberOfLinks == 1` and are not referenced by any active environment in `vault\environments\python`.
- **Recommended Action:**
  Run ULVO cache pruning with dry-run verification:
  ```powershell
  # To preview:
  uv cache prune --cache-dir "E:\Workspace\Active\ULVO\vault\packages\python\uv-cache" --dry-run
  # To execute with operator approval:
  uv cache prune --cache-dir "E:\Workspace\Active\ULVO\vault\packages\python\uv-cache"
  ```
- **Estimated Reclaimed Storage on E:** ~4.97 GB.

---

## 2. Summary of Additional Reclaimable Storage

| Category | Target Path | Physical Reclaimable | Risk Profile | Operator Action |
| :--- | :--- | :--- | :--- | :--- |
| **Ruby MSYS2 Duplicate** | `C:\Ruby40-x64\msys64` | 953.33 MB (C:) | Low (Fallback verified) | Approval required |
| **Orphaned Envs** | `vault\environments\python\env_astrarun_*` | ~2,813 MB (E:) | Low (Historical test runs) | Approval required |
| **Dangling uv Archives** | `vault\packages\python\uv-cache\archive-v0` | ~4,970 MB (E:) | Very Low (Dangling cache) | Approval required |
| **Total Additional Potential** | — | **~8.73 GB** | — | — |
