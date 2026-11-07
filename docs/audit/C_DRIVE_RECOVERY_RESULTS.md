# ULVO — C: Drive Physical Storage Recovery Results

**Execution Date:** 2026-11-07  
**Host Platform:** Windows 10.0.26300 (x86_64)  
**Target Drive:** Volume C:  
**Reclamation Method:** Safe cache redirection, native package-manager pruning, and disposable temporary run purging.

---

## 1. Storage Metric Telemetry

| Measurement Stage | C: Free Bytes | C: Free GiB | C: Free GB | Status |
| :--- | :--- | :--- | :--- | :--- |
| **Pre-Flight Baseline** | `22,929,784,832` | 21.355 GiB | 22.930 GB | Baseline captured |
| **Post Priority A (uv cache redirection & clean)** | `28,363,091,968` | 26.415 GiB | 28.363 GB | +5,433,307,136 bytes (+5.433 GB) |
| **Post Priority B (_npx ephemeral run cleanup)** | `29,109,317,632` | 27.110 GiB | 29.109 GB | +746,225,664 bytes (+746.23 MB) |
| **Post Priority C (pacman package cache clean)** | `29,685,329,920` | 27.646 GiB | 29.685 GB | +576,012,288 bytes (+576.01 MB) |
| **Final Net Recovery** | **+6,755,545,088 bytes** | **+6.292 GiB** | **+6.756 GB** | **VERIFIED PASS** |

---

## 2. Resource-by-Resource Execution Receipts

### Priority A: Scoop uv Cache Redirection & Pruning
- **Previous Location:** `C:\Users\hp\scoop\persist\uv\cache\archive-v0`
- **Initial Footprint:** 37,709 files, 5,108.60 MB physical (5,128.53 MB total cache).
- **Execution Actions:**
  1. Set persistent user-level environment variable:
     ```powershell
     [Environment]::SetEnvironmentVariable("UV_CACHE_DIR", "E:\Workspace\Active\ULVO\vault\packages\python\uv-cache", "User")
     ```
  2. Verified `uv cache dir` resolves to `E:\Workspace\Active\ULVO\vault\packages\python\uv-cache`.
  3. Cleaned Scoop uv persist cache via native CLI:
     ```cmd
     uv.exe cache clean --cache-dir "C:\Users\hp\scoop\persist\uv\cache"
     ```
- **Observed Command Output:**
  ```text
  Clearing cache at: C:\Users\hp\scoop\persist\uv\cache
  Removed 38336 files (5.0GiB)
  ```
- **Post-Pruning Remaining Files:** 1 lockfile (0 bytes).
- **Reclaimed Physical Bytes:** `5,433,307,136 bytes` (5.433 GB).

### Priority B: npm / npx Ephemeral Execution Cache
- **Location:** `C:\Users\hp\AppData\Local\npm-cache\_npx`
- **Initial Footprint:** 4 ephemeral execution folders (`15c61037b1978c83`, `705d23756ff7dacc`, `a1722018f28f9df2`, `e32f911d22db94fe`), 29,361 files, 654.98 MB.
- **Execution Actions:**
  1. Executed `npm cache clean --force` (purged dangling index/lock state).
  2. Purged transient `_npx` one-off execution folders via PowerShell safe deletion.
- **Post-Pruning Remaining Files:** 1 sentinel file (0 bytes).
- **Reclaimed Physical Bytes:** `746,225,664 bytes` (746.23 MB).

### Priority C: MSYS2 Pacman Cached Package Archives
- **Location:** `C:\msys64\var\cache\pacman\pkg`
- **Initial Footprint:** 232 compressed tarball archives (`.pkg.tar.zst`), 688.22 MB.
- **Execution Actions:**
  1. Invoked pacman cache cleaner within MSYS2 bash environment:
     ```bash
     /usr/bin/pacman -Scc --noconfirm
     ```
  2. Verified active installed toolchains in `/usr/bin` and `/ucrt64/bin` remained intact and fully functional.
- **Post-Pruning Remaining Files:** 0 files, 0 bytes.
- **Reclaimed Physical Bytes:** `576,012,288 bytes` (576.01 MB).

---

## 3. Preserved C: Drive Development Assets

All production runtimes and user environments on C: were strictly preserved without modification:
1. **Windows System & Driver Components:** NVIDIA GeForce RTX 2050 display driver and CUDA runtime drivers untouched.
2. **Oracle JRE 8:** `C:\Program Files\Java\jre1.8.0_451` untouched.
3. **Eclipse Adoptium Temurin JDK 21:** `C:\Program Files\Eclipse Adoptium\jdk-21.0.4.7-hotspot` preserved and verified.
4. **Node.js LTS (nvm-windows):** `C:\Users\hp\AppData\Roaming\nvm\v24.15.0` (with symlink `C:\Program Files\nodejs`) preserved.
5. **Ruby 4.0.1 & Embedded MSYS2:** `C:\Ruby40-x64` preserved intact with full native gem compilation functionality intact.
6. **Standalone MSYS2:** `C:\msys64` preserved intact with active compilers and build tools.
