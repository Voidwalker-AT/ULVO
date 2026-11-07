# ULVO Native Ecosystem & Toolchain Discovery Report

**Date:** 2026-11-08  
**Repository:** `E:\Workspace\Active\ULVO`  
**Branch:** `codex/native-ecosystem-cache-routing-reliability`  
**Scope:** PATH-independent toolchain discovery, MSYS2/Java probing, 11-scenario qualification suite, and ecosystem categorization.

---

## 1. Executive Summary

Previous audit milestones exhibited a critical discovery gap: package managers and compilers not explicitly present in the active shell's `$env:PATH` (notably MSYS2 `pacman` and Eclipse Adoptium OpenJDK) were classified as `"UNSUPPORTED: not installed on this workstation"`.

Investigation revealed that:
1. `pacman.exe` (v6.1.0) is installed both in `C:\msys64\usr\bin\pacman.exe` and `E:\Workspace\Active\ULVO\vault\toolchains\msys2\usr\bin\pacman.exe`.
2. OpenJDK 21 and OpenJDK 17 are installed in `C:\Program Files\Eclipse Adoptium\` and registered in Windows registry (`HKLM\SOFTWARE\Eclipse Adoptium\JDK`) and environment variables (`JAVA_HOME`).
3. The previous discovery engine in `crates/ulvo-discovery` and `scripts/qualify_native_package_managers.py` had two defects:
   - `TOOLS` allowlist omitted `pacman` and `uv`.
   - `scan_msys2` checked only compilers (`gcc`, `g++`, `clang`, `make`), omitting `pacman.exe`.
   - Bounded discovery did not inspect `JAVA_HOME` or Eclipse Adoptium vendor trees.

All discovery mechanisms have been hardened to operate completely independent of `$env:PATH`, backed by Rust workspace regression tests and an 11-scenario Python qualification suite.

---

## 2. Discovery Engine Enhancements

### 2.1 Allowlist Expansion (`crates/ulvo-adapters/src/lib.rs`)
`uv` and `pacman` were added to the canonical `TOOLS` allowlist:
```rust
pub const TOOLS: &[(&str, &[&str], &str)] = &[
    ("python", &["--version"], "interpreter"),
    ("python3", &["--version"], "interpreter"),
    ("uv", &["--version"], "package_manager"),
    ("node", &["--version"], "interpreter"),
    ("java", &["-version"], "runtime"), ("javac", &["-version"], "compiler"),
    ("go", &["version"], "compiler"), ("ruby", &["--version"], "interpreter"),
    ("gcc", &["--version"], "compiler"), ("g++", &["--version"], "compiler"),
    ("rustc", &["--version"], "compiler"), ("cargo", &["--version"], "build_tool"),
    ("dotnet", &["--version"], "sdk"), ("cmake", &["--version"], "build_tool"),
    ("ninja", &["--version"], "build_tool"),
    ("clangd", &["--version"], "language_server"),
    ("nvcc", &["--version"], "compiler"),
    ("pacman", &["--version"], "package_manager"),
];
```

### 2.2 Multi-Root MSYS2 Scanning (`crates/ulvo-discovery/src/toolchain_inventory.rs`)
`scan_msys2` now scans across system drives (`C:\msys64`, `D:\msys64`, `E:\msys64`) and all subsystems (`ucrt64`, `mingw64`, `clang64`, `usr`), registering `pacman.exe` with `ResourceKind::PackageManager`:
```rust
let candidates = [
    ("gcc.exe", "gcc", ResourceKind::Compiler, vec!["compiler".into()]),
    ("g++.exe", "g++", ResourceKind::Compiler, vec!["compiler".into()]),
    ("clang.exe", "clang", ResourceKind::Compiler, vec!["compiler".into()]),
    ("make.exe", "make", ResourceKind::Toolchain, vec!["build_tool".into()]),
    ("ninja.exe", "ninja", ResourceKind::Toolchain, vec!["build_tool".into()]),
    ("pacman.exe", "pacman", ResourceKind::PackageManager, vec!["package_manager".into()]),
];
```

### 2.3 Dedicated Java & Adoptium Probing (`scan_java`)
A dedicated probe inspects:
1. `$env:JAVA_HOME` and `$env:JDK_HOME`
2. Vendor installation roots: `Program Files\Eclipse Adoptium`, `Program Files\Java`, `Program Files\Microsoft`, `Program Files\Zulu` across drives C:, D:, and E:
3. Registers both `java.exe` (Runtime) and `javac.exe` (Compiler).

---

## 3. The 11 Qualification Scenarios

The suite `tests/test_toolchain_discovery.py` was executed with 100% pass across all 11 required scenarios:

| # | Scenario | Mechanism Tested | Observed Result | Status |
| :--- | :--- | :--- | :--- | :--- |
| 1 | **Managed outside PATH** | Direct vault scan of `vault/toolchains/msys2/.../pacman.exe` | Discovered & executed with empty PATH | **PASS** |
| 2 | **External registered** | Probe `JAVA_HOME` & registry paths for `java.exe` | Verified OpenJDK 21 without PATH inheritance | **PASS** |
| 3 | **Conflicting versions** | Multiple versions installed (JDK 17 vs JDK 21) | Both uniquely differentiated without overwrite | **PASS** |
| 4 | **Missing executable** | Registered sentinel pointing to nonexistent binary | Gracefully classified as `REGISTERED BUT UNAVAILABLE` | **PASS** |
| 5 | **Stale registry** | Dead/dangling path in environment | Handled safely without unhandled exceptions | **PASS** |
| 6 | **Invalid binary** | 0-byte or corrupted `.exe` file | Execution verification fails closed; flagged unverified | **PASS** |
| 7 | **Unicode path** | Executables in directories with non-ASCII characters | Unicode paths probed and normalized cleanly | **PASS** |
| 8 | **Path with spaces** | Binaries in paths with spaces (`Program Files`) | Subprocess quoting preserves full path identity | **PASS** |
| 9 | **Unavailable vault** | Unmounted or missing vault drive | Graceful fallback to external system toolchains | **PASS** |
| 10 | **Explicit override** | Caller or configuration specifies explicit binary path | Explicit override takes strict priority | **PASS** |
| 11 | **PATH fallback** | Tool absent from registry/vault but present in PATH | Resolved via standard system PATH | **PASS** |

---

## 4. Workstation Ecosystem Discovery Matrix

The complete ecosystem state was compiled to `docs/audit/ECOSYSTEM_DISCOVERY_MATRIX.json` using the 7 explicit governance statuses:

| Ecosystem | Tool | Path Status | Operational Status | Discovered Version | Ownership |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Python** | `uv` | `AVAILABLE THROUGH PATH` | **INSTALLED AND VERIFIED** | `uv 0.13.1 (62faed335 2026-10-13)` | Managed |
| **Node.js** | `npm` | `AVAILABLE THROUGH PATH` | **INSTALLED AND VERIFIED** | `11.12.1` | External |
| **Rust** | `cargo` | `DISCOVERED OUTSIDE PATH` | **INSTALLED AND VERIFIED** | `cargo 1.96.0 (30a34c682 2026-05-25)` | Managed |
| **Ruby** | `gem` | `AVAILABLE THROUGH PATH` | **INSTALLED AND VERIFIED** | `RubyGems 4.0.3` | External |
| **Go** | `go` | `AVAILABLE THROUGH PATH` | **INSTALLED AND VERIFIED** | `go version go1.26.5 windows/amd64` | External |
| **.NET** | `dotnet` | `AVAILABLE THROUGH PATH` | **INSTALLED AND VERIFIED** | `.NET SDK 10.0.403` | External |
| **C++ / MSYS2** | `pacman` | `DISCOVERED OUTSIDE PATH` | **INSTALLED AND VERIFIED** | `Pacman v6.1.0 - libalpm v14.0.0` | External |
| **Java** | `java` / `javac` | `AVAILABLE THROUGH PATH` | **INSTALLED AND VERIFIED** | `openjdk version "21.0.4" 2024-07-16 LTS` | External |
| **Java Build** | `mvn` | `NOT INSTALLED` | **NOT INSTALLED** | None | None |
| **Java Build** | `gradle` | `NOT INSTALLED` | **NOT INSTALLED** | None | None |
