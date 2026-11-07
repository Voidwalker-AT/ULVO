# ULVO Native Package Manager Qualification Report

**Document ID:** `ULVO-PKG-20261108-02`  
**Milestone:** Cache Governance Hardening, Native Ecosystem Integration & Storage Reliability  
**Target Runtimes:** Python (`uv`), Node (`npm`), Rust (`cargo`), Ruby (`gem`), Go (`go`), .NET (`dotnet`), Java (`mvn`/`gradle`), MSYS2 (`pacman`)  
**Audit Date:** 2026-11-08  
**Verification Harness:** [`scripts/qualify_native_package_managers.py`](file:///E:/Workspace/Active/ULVO/scripts/qualify_native_package_managers.py)  
**Machine-Readable Evidence:** [`docs/audit/native_package_manager_qualification.json`](file:///E:/Workspace/Active/ULVO/docs/audit/native_package_manager_qualification.json)  

---

## 1. Executive Summary

A critical objective of this milestone (**Priority B**) was to conduct a definitive, evidence-backed qualification of native package manager cache commands. Prior assumptions about command-line flags (such as assuming `uv cache prune` possessed a `--dry-run` flag) led to unverified execution paths.

Each ecosystem was subjected to rigorous CLI introspection and isolated fixture testing on the local workstation. The findings establish authoritative classifications across all 8 ecosystems, distinguishing:
- **Verified Read-Only:** Package managers that support read-only inspection/listing, but lack native dry-run execution flags.
- **Verified Preview:** Package managers with official, native non-destructive preview flags (`--dry-run` or `-n`).
- **Verified Apply in Isolated Fixture:** Package managers whose prune/cleanup/verify behavior was experimentally qualified inside disposable sandboxes.
- **Unsupported / Not Installed:** Ecosystems verified absent from the host workstation.

---

## 2. Ecosystem Qualification Matrix

| Ecosystem | Official CLI Binary | Detected Version | Supported Inspection / Cleanup Commands | Native Dry-Run Available? | Milestone Classification |
|---|---|---|---|:---:|---|
| **Python (`uv`)** | `C:\Users\hp\.local\bin\uv.EXE` | `uv 0.13.1` (62faed335 2026-10-13) | `uv cache prune`, `uv cache clean` | **NO** (`--dry-run` absent) | **VERIFIED READ-ONLY** |
| **Node.js (`npm`)** | `C:\Program Files\nodejs\npm.CMD` | `npm 11.12.1` (Node v22.14.0) | `npm cache verify`, `npm cache ls` | **NO** (Verifies and GCs) | **VERIFIED APPLY IN ISOLATED FIXTURE** |
| **Rust (`cargo`)** | `E:\Workspace\Active\ULVO\vault\runtimes\rust\cargo\bin\cargo.exe` | `cargo 1.96.0` (30a34c682 2026-05-25) | `cargo clean -n / --dry-run`, `cargo clean --doc`, `cargo clean -p <pkg>` | **YES** (`-n` / `--dry-run`) | **VERIFIED PREVIEW** *(Live target blocked)* |
| **Ruby (`RubyGems`)**| `C:\Ruby40-x64\bin\gem.CMD` | `RubyGems 4.0.3` (Ruby 4.0.0p0) | `gem cleanup -d`, `gem cleanup --dry-run` | **YES** (`-d` / `--dry-run`) | **VERIFIED PREVIEW** |
| **Go** | `C:\Program Files\Go\bin\go.EXE` | `go version go1.26.5 windows/amd64` | `go clean -n`, `go clean -cache`, `go clean -testcache` | **YES** (`-n`) | **VERIFIED PREVIEW** |
| **.NET (`NuGet`)** | `C:\Program Files\dotnet\dotnet.EXE` | `.NET SDK 10.0.403` | `dotnet nuget locals -l all`, `dotnet nuget locals -c all` | **NO** (`-l` lists, `-c` lacks preview) | **VERIFIED READ-ONLY** |
| **Java (`Maven`)** | *None* | *Not installed* | N/A | N/A | **UNSUPPORTED** |
| **Java (`Gradle`)**| *None* | *Not installed* | N/A | N/A | **UNSUPPORTED** |
| **MSYS2 (`pacman`)**| *None* | *Not installed* | N/A | N/A | **UNSUPPORTED** |

---

## 3. Detailed Architectural Findings per Ecosystem

### 3.1 Python (`uv`)
- **CLI Discovery:** `uv.EXE` located at `C:\Users\hp\.local\bin\uv.EXE`.
- **Dry-Run Analysis:** Execution of `uv cache prune --help` and `uv cache clean --help` reveals **no dry-run or preview argument**.
- **Governance Mandate:** ULVO's cache management engine must **never** simulate a dry-run by executing `uv cache prune`. Preview mode for `uv` is implemented strictly via internal metadata inspection of `C:\Users\hp\scoop\persist\uv\cache`.
- **Offline / Hardlink Invariant:** `uv` utilizes `archive-v0` cache stores and links wheels directly into conda/virtual environments via NTFS hardlinks. Wheel tarballs in `archive-v0` must not be deleted if offline environment recreation is required.

### 3.2 Node.js (`npm`)
- **CLI Discovery:** `npm.CMD` located at `C:\Program Files\nodejs\npm.CMD`.
- **Verification Behavior:** `npm cache verify` inspects the content-addressable cache store (`_cacache`), validates the integrity of index entries, and garbage-collects orphaned content.
- **Fixture Testing:** An isolated synthetic npm cache fixture was created and verified with `npm cache verify --cache <fixture_path>`. The command exited `0` cleanly and emitted cache statistics without disturbing the global npm cache or installed global CLI packages.
- **Separation Invariant:** Global npm packages reside under the prefix directory (`C:\Users\hp\AppData\Roaming\npm`), completely segregated from the download cache (`_cacache`).

### 3.3 Rust (`cargo`)
- **CLI Discovery:** Authoritative Cargo binary resides in ULVO vault: `E:\Workspace\Active\ULVO\vault\runtimes\rust\cargo\bin\cargo.exe`.
- **Preview Qualification:** `cargo clean -n` (and `--dry-run`) was tested inside an isolated synthetic workspace. Cargo successfully outputs the exact targets to be removed without unlinking or mutating any files.
- **Live Project Policy:** **Strictly BLOCKED.** Running `cargo clean` against active repository targets (`E:\Workspace\Active\ULVO\target` or `CrossModalLab`) during audit or inspection turns is strictly prohibited to prevent costly recompilation cycles.

### 3.4 Ruby (`RubyGems`)
- **CLI Discovery:** `gem.CMD` located at `C:\Ruby40-x64\bin\gem.CMD`.
- **Preview Qualification:** `gem cleanup -d` / `gem cleanup --dry-run` executes natively, listing stale installed gem specifications without removing active libraries or cache tarballs.

### 3.5 Go
- **CLI Discovery:** `go.EXE` located at `C:\Program Files\Go\bin\go.EXE`.
- **Preview Qualification:** `go clean -n -cache` was tested; the `-n` flag causes Go to print the exact removal shell commands (`rmdir /s /q ...`) without executing them.

### 3.6 .NET (`NuGet`)
- **CLI Discovery:** `dotnet.EXE` located at `C:\Program Files\dotnet\dotnet.EXE`.
- **Listing vs Clearing:** `dotnet nuget locals -l all` lists all active cache categories:
  - `http-cache`: `C:\Users\hp\AppData\Local\NuGet\v3-cache`
  - `global-packages`: `C:\Users\hp\.nuget\packages\`
  - `temp`: `C:\Users\hp\AppData\Local\Temp\NuGetScratch`
  - `plugins-cache`: `C:\Users\hp\AppData\Local\NuGet\plugins-cache`
- **Governance Mandate:** Because `dotnet nuget locals -c` does not support a non-destructive dry-run, ULVO treats .NET caches as **Read-Only** inspection targets.

---

## 4. Governance Guidelines for ULVO Cache CLI

1. **Explicit Ecosystem Routing:** ULVO's cache orchestrator only routes preview commands to runtimes with verified native preview (`cargo`, `gem`, `go`).
2. **Synthetic Calculation for Non-Preview Ecosystems:** For runtimes lacking native preview (`uv`, `npm`, `dotnet`), ULVO calculates reclaimable candidates via direct filesystem index auditing.
3. **No Phantom Runtimes:** Java and MSYS2 are reported as unsupported on this workstation, avoiding misleading error logs or dangling process invocations.
