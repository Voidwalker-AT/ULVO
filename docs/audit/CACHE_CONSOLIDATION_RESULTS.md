# ULVO — Cache Consolidation & Redirection Results

**Execution Date:** 2026-11-07  
**Host Platform:** Windows 10.0.26300 (x86_64)  
**Objective:** Eliminate multi-GB cache divergence between C: and E:, establishing ULVO's vault as the single authoritative package cache.

---

## 1. Divergence Diagnosis & Problem Statement

Prior to consolidation:
- **Scoop uv Cache Divergence:** Scoop defaulted `UV_CACHE_DIR` to `C:\Users\hp\scoop\persist\uv\cache`, which accumulated **5,128.53 MB (5.13 GB)** of wheels, sdists, and extracted archives on C:.
- **ULVO Vault Cache:** ULVO maintained its own parallel cache on E: at `E:\Workspace\Active\ULVO\vault\packages\python\uv-cache` (**16,673.31 MB**).
- **Resulting Inefficiency:** Every package installed across machine workflows was duplicated between C: and E:, wasting over 5.1 GB of high-speed NVMe storage on C: without any architectural or isolation benefit.

---

## 2. Consolidation Implementation & Receipts

### Step 1: Environment Redirection
- **Target Variable:** `UV_CACHE_DIR`
- **Scope:** Persistent User Environment (`[EnvironmentVariableTarget]::User`)
- **Configured Target Value:** `E:\Workspace\Active\ULVO\vault\packages\python\uv-cache`
- **Verification:**
  ```powershell
  [Environment]::GetEnvironmentVariable("UV_CACHE_DIR", "User")
  # Returns: E:\Workspace\Active\ULVO\vault\packages\python\uv-cache
  uv cache dir
  # Returns: E:\Workspace\Active\ULVO\vault\packages\python\uv-cache
  ```

### Step 2: Safe Native Pruning of Superseded Cache on C:
- Executed `uv.exe cache clean --cache-dir "C:\Users\hp\scoop\persist\uv\cache"`
- **Observed Command Telemetry:**
  ```text
  Clearing cache at: C:\Users\hp\scoop\persist\uv\cache
  Removed 38336 files (5.0GiB)
  ```
- **Physical Space Reclaimed on C:** **5,433,307,136 bytes** (5.433 GB).
- **Remaining on C:** 1 lockfile (0 bytes).

### Step 3: Vault Cache Deduplication & Hardlink Structure
- By consolidating all uv operations to `E:\Workspace\Active\ULVO\vault\packages\python\uv-cache`, new environments created with `--link-mode=hardlink` directly link files into `vault\environments\python\<env_name>`.
- Zero duplicate physical bytes are allocated across future environment builds.

---

## 3. Package Cache Summary Table

| Ecosystem | Previous Cache Location | New Consolidated Location | Reclaimed on C: | Reclaimed on E: |
| :--- | :--- | :--- | :--- | :--- |
| **Python (uv)** | `C:\Users\hp\scoop\persist\uv\cache` | `E:\Workspace\Active\ULVO\vault\packages\python\uv-cache` | 5,433.31 MB | 0 MB (reused) |
| **Node.js (npm/npx)** | `C:\Users\hp\AppData\Local\npm-cache\_npx` | Pruned (ephemeral disposable cache) | 746.23 MB | 0 MB |
| **MSYS2 (pacman)** | `C:\msys64\var\cache\pacman\pkg` | Pruned (clean archive cache) | 576.01 MB | 0 MB |
| **Rust / Cargo Tests** | `E:\Workspace\Active\ULVO\target\debug\deps` | Pruned (46 superseded build artifacts) | 0 MB | 1,022.08 MB |
| **Total Reclaimed** | — | — | **6,755.55 MB** | **1,022.08 MB** |
