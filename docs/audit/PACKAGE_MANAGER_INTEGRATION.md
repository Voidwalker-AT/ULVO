# ULVO Package Manager Integration & Maintenance Protocol

**Document ID:** `PROT-PACKAGE-MANAGER-INTEGRATION-20261108`  
**Repository:** `E:\Workspace\Active\ULVO`  
**Vault Root:** `E:\Workspace\Active\ULVO\vault`  
**Date:** 2026-11-08  
**Status:** QUALIFIED & ADOPTED  

---

## 1. Principles of Package Manager Governance

Native package managers possess proprietary caching structures, index hashing mechanisms, and lockfile invariants.
ULVO interfaces with package managers strictly through their official, supported CLI commands and filesystem semantics.
Direct mutation or manual deletion of opaque internal caches (such as npm `_cacache` or uv `archive-v0`) without coordinating with the native tool is strictly prohibited.

---

## 2. Ecosystem Specific Integration & Maintenance Protocols

### 2.1 Python (`uv` & `pip`)
- **Installed Version:** `uv 0.13.1 (62faed335 2026-10-13 x86_64-pc-windows-msvc)`
- **Native Cache Root:** `C:\Users\hp\scoop\persist\uv\cache` (and vault mirror in `vault\packages\python\uv-cache`)
- **Inspection Commands:**
  - `uv cache dir`: Resolves active cache root.
  - `uv cache prune --dry-run`: Previews dangling, superseded, or corrupted wheel entries without deleting them.
- **Maintenance Protocol:**
  - Never manually delete entries from `archive-v0` while environments are active.
  - Hardlink count alone (`st_nlink == 1`) is **not** sufficient authorization for deletion; check if the wheel is an offline-pinned dependency required by a quiescent project.
  - Reversible cleanup is executed via `uv cache prune` or through ULVO's planned dry-run cycle (`ulvo cache clear --python`).

### 2.2 Node.js (`npm`, `pnpm`, `yarn`)
- **Installed Version:** `node v24.15.0`, `npm`
- **Native Cache Root:** `%LOCALAPPDATA%\npm-cache` (Content-Addressable `_cacache`)
- **Inspection Commands:**
  - `npm cache verify`: Recomputes content integrity hashes for all indexed tarballs, garbage-collects orphaned index records, and reports total cache size.
- **Maintenance Protocol:**
  - Do NOT manually traverse or delete files inside `_cacache\content-v2` or `_cacache\index-v5`. Direct tampering invalidates the SHA-512 index and causes subsequent `npm install` failures.
  - Distinguish global packages (`%APPDATA%\npm\node_modules`) and project dependencies (`node_modules`) from the cache. Global packages are never treated as disposable cache.
  - Cleanup must be initiated via `npm cache clean --force` or verified GC via `npm cache verify`.

### 2.3 Rust (`cargo` & `rustup`)
- **Installed Version:** `cargo 1.96.0 (30a34c682 2026-05-25)`
- **Native Cache Roots:**
  - Toolchain: `vault\runtimes\rust\rustup\toolchains\1.96.0-x86_64-pc-windows-gnu`
  - Cargo Home: `vault\runtimes\rust\cargo` (`registry\index`, `registry\cache`, `git\db`)
  - Project Targets: `target\debug`, `target\release`
- **Inspection Commands:**
  - `cargo clean --doc`: Safely cleans compiled documentation without invalidating compiler crates.
  - `cargo check`: Verifies source compilation without writing heavy debug binaries.
- **Maintenance Protocol:**
  - Distinguish registry tarballs (`registry\cache\*.crate`) from unpacked source (`registry\src`) and build outputs (`target\`).
  - Do NOT execute blanket `cargo clean` across all workspaces. Purging `target/release` forces expensive recompilation of release binaries.
  - Timestamp-based heuristic pruning (e.g. deleting files older than 30 days) is strictly rejected because infrequently modified core dependencies are needlessly re-downloaded.

### 2.4 Java / JVM (`mvn` & `gradle`)
- **Installed Version:** `OpenJDK 21.0.4+7-LTS (Temurin)`
- **Native Cache Roots:** `%USERPROFILE%\.m2\repository`, `%USERPROFILE%\.gradle\caches`
- **Maintenance Protocol:**
  - Maven and Gradle do not expose an official safe CLI dry-run preview for pruning dependencies.
  - ULVO reports JVM dependency cache size and marks them as **PROTECTED / HOST_OWNED**.
  - No automated deletion of `.m2` or `.gradle` is attempted without explicit operator instruction.

### 2.5 Ruby (`RubyInstaller` & `RubyGems`)
- **Installed Version:** `ruby 4.0.1 [x64-mingw-ucrt]`
- **Native Cache Roots:** `C:\Ruby40-x64\lib\ruby\gems\4.0.0\cache`
- **Inspection Commands:**
  - `gem cleanup --dry-run`: Previews older, superseded gem versions whose newer versions are installed.
- **Maintenance Protocol:**
  - Run `gem cleanup -d` to inspect superseded gems.
  - Never purge active gems referenced by current `Gemfile.lock`.

### 2.6 Go, .NET, and MSYS2
- **Go (`go1.26.5`):** Clean build cache via `go clean -cache -dryrun` if supported; preserve module cache `pkg\mod`.
- **.NET (`10.0.403`):** Clean HTTP cache via `dotnet nuget locals http-cache --clear` (preview via `--list`).
- **MSYS2 (`pacman`):** Maintain package database in `vault\toolchains\msys2`; clean downloaded tarballs via `pacman -Sc` only upon operator approval.

---

## 3. Package Manager Integration Support Matrix

| Ecosystem | Package Manager | Cache Inspection | Preview Supported? | Native Pruning Command | ULVO Integration Status |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Python** | `uv` / `pip` | `uv cache dir` | **YES** (`--dry-run`) | `uv cache prune` | **FULLY INTEGRATED** (`ulvo cache clear --python`) |
| **Node.js** | `npm` | `npm config get cache` | **YES** (`verify`) | `npm cache verify` | **INTEGRATED** (`ulvo cache clear --node`) |
| **Rust** | `cargo` | `cargo metadata` | **YES** (`cargo check`) | `cargo clean -p <crate> --doc` | **INTEGRATED** (`ulvo cache clear --rust`) |
| **Ruby** | `gem` / `bundler` | `gem env cache` | **YES** (`--dryrun`) | `gem cleanup -d` | **INTEGRATED** (`ulvo cache clear --ruby`) |
| **JVM** | `mvn` / `gradle` | Host `.m2` scan | **NO** (CLI limitation) | Manual / Host owned | **READ-ONLY AUDIT** (`ulvo cache clear --java`) |
| **Go** | `go modules` | `go env GOCACHE` | **PARTIAL** | `go clean -cache` | **READ-ONLY AUDIT** (`ulvo cache clear --go`) |
| **.NET** | `nuget` | `dotnet nuget locals -l` | **YES** (`--list`) | `dotnet nuget locals -c` | **INTEGRATED** (`ulvo cache clear --dotnet`) |
