# ULVO Ecosystem Cache Adapter Matrix

**Audit Reference:** UC-CAM-20261107  
**Date:** November 7, 2026  
**Implementation:** `crates/ulvo-services/src/cache_governance.rs`  
**Host:** Windows 10 x86_64 (DESKTOP-ULVO)  

---

## 1. Overview

The ULVO cache governance engine provides tailored adapters for 8 primary development ecosystems. Each adapter encapsulates the specific lifecycle, caching mechanics, and safety invariants of its language toolchain.

The following matrix documents the operational policies, target paths, preservation requirements, and implementation status for each ecosystem adapter.

---

## 2. Comprehensive Ecosystem Adapter Matrix

| Ecosystem | Toolchain / Manager | Canonical Cache Path | Disposable Artifacts (Eligible for Cleanup) | Preserved Artifacts (STRICTLY PROTECTED) | Safety Preflight Checks | Status on Workstation |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **Python** | `uv`, `pip`, `virtualenv` | `vault\packages\python\uv-cache`<br>`%LOCALAPPDATA%\uv\cache` | `archive-v0/` unreferenced wheel extractions (`nlink=1`), temporary build wheels, unpinned cache | `wheels-v7/` (pristine offline wheels), `sdists-v10/`, `simple-v26/` index metadata, shared packages | Open handle check, link count verification (`nlink==1`), active process lease scan | **ACTIVE / FULLY CONFIGURED** |
| **Rust** | `cargo`, `rustc`, `rustup` | `target\debug`, `target\release`<br>`vault\runtimes\rust\cargo` | `target\debug\deps\*.rlib` superseded build objects, `target\debug\incremental`, `*.pdb` debug symbols | Active binary targets, `cargo\registry\index`, `cargo\registry\cache\*.crate`, installed toolchain sysroots | `cargo.lock` presence check, build lock (`.cargo-lock`), running `cargo.exe` or `rustc.exe` process scan | **ACTIVE / FULLY CONFIGURED** |
| **Node.js** | `npm`, `npx`, `pnpm` | `%APPDATA%\npm-cache`<br>`%LOCALAPPDATA%\npm-cache` | `_cacache\tmp\*`, `_npx\*` temporary package runs, stale download tarballs | Global modules, global prefix packages, lockfiles, active `package-lock.json` mappings | Scan for running `node.exe` processes, open file lock verification | **CONFIGURED** |
| **C / C++** | `msys64`, `gcc`, `clang`, `msvc` | `vault\toolchains\msys2\var\cache\pacman\pkg`<br>`C:\msys64\var\cache\pacman\pkg` | Pacman cached package archives (`*.pkg.tar.zst`), scratch compilation binaries, debug object dumps | Installed headers (`/include`), toolchain binaries (`/bin`), dynamic runtime libraries (`/lib`) | Verification that package is already unpacked in `/usr` or `/mingw64` | **ACTIVE / FULLY CONFIGURED** |
| **Ruby** | `ruby`, `gem`, `bundler`, `ridk` | `C:\Ruby40-x64\lib\ruby\gems\4.0.0\cache`<br>`vault\packages\ruby\gems\cache` | Cached `.gem` archive tarballs, native extension build directories (`mkmf.log`, temporary objects) | Installed gem lib trees, `C:\Ruby40-x64\msys64` native toolchain, bin shims | Scan for running `ruby.exe`, invariant check on MSYS2 isolation | **ACTIVE / FULLY CONFIGURED** |
| **Java** | `maven`, `gradle`, `jdk` | `%USERPROFILE%\.m2\repository`<br>`%USERPROFILE%\.gradle\caches` | `.gradle\caches\transforms-*`, `.gradle\caches\jars-*`, partially resolved artifact downloads | Released `.jar` and `.pom` libraries with active project references, JDK runtimes | Scan for running `java.exe`, Gradle daemon locks (`gradle.lock`) | **CONFIGURED / MONITORED** |
| **Go** | `go build`, `go clean` | `%USERPROFILE%\go\pkg\mod\cache`<br>`%LOCALAPPDATA%\go-build` | `go-build` build cache items, expired download staging entries | Active module source packages, vendor directories, Go SDK toolchain | Scan for running `go.exe` processes, lockfile inspection | **NOT CONFIGURED** (Gracefully skipped with clean diagnostic) |
| **.NET** | `dotnet`, `nuget` | `%USERPROFILE%\.nuget\packages`<br>`%LOCALAPPDATA%\NuGet\v3-cache` | Temporary package downloads (`*.nupkg.tmp`), orphaned HTTP response caches | Installed NuGet package versions referenced by active `.csproj` / `.sln` | Scan for running `dotnet.exe` processes, Visual Studio locks | **NOT CONFIGURED** (Gracefully skipped with clean diagnostic) |

---

## 3. Adapter Implementation Highlights (`cache_governance.rs`)

### 3.1 Python Adapter (`scan_python_disposable`)
- **Inspection Logic:** Identifies unreferenced wheel extraction directories inside `archive-v0/`.
- **Link-Count Rule:** Validates that extracted files have `nNumberOfLinks == 1`. If hardlinked to any active virtual environment (`nNumberOfLinks > 1`), the item is strictly categorized as `IN_USE` and excluded from the disposable plan.
- **Offline Safeguard:** Never schedules `wheels-v7` or `sdists-v10` for deletion, ensuring offline installations and reproducibility remain 100% operational.

### 3.2 Rust Adapter (`scan_rust_disposable`)
- **Inspection Logic:** Traverses `target/debug/deps` and incremental cache roots.
- **Superseded Binary Detection:** Compares hash suffixes on `.rlib`, `.rmeta`, and debug binaries against the most recent compilation timestamps.
- **Lock Protection:** Aborts immediately if `.cargo-lock` exists or if `cargo.exe` is observed in the OS process list.

### 3.3 Scratch Adapter (`scan_scratch_disposable`)
- **Inspection Logic:** Scans `vault/scratch` for ephemeral benchmark dumps, compilation tests, and temporary directories prefixed with `bench_` or `test_`.
- **Safety Window:** Only targets scratch items older than the minimum safety retention window (1 hour), preserving active test sandboxes.

### 3.4 Unconfigured Toolchain Handling (Go & .NET)
- When invoked via `ulvo cache clear --go` or `ulvo cache clear --dotnet`, the CLI does NOT fail silently or return fake 0-byte plans.
- Instead, it emits:
  ```
  [GO] Status: NOT CONFIGURED (No local go SDK cache detected at %USERPROFILE%\go)
  [DOTNET] Status: NOT CONFIGURED (No local nuget cache detected)
  ```
- This behavior enforces the Zero Silent No-Op invariant.
