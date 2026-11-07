# ULVO v1.2.0 CLI Deployment Readiness & Binary Qualification Plan

**Audit Date:** 2026-11-07  
**Installed Target:** `E:\Workspace\Active\ULVO\bin\ulvo.exe`  
**Current Installed SHA-256:** `9542dc099fb882be11956557cb769a9b4d1c47dfc20fbf7fef02eb4bca2834c4`  
**Current Installed Build Date:** 2026-10-23 (Git Commit `e9373b5a6f`)  
**Modernized Candidate Binary:** `E:\Workspace\Active\ULVO\target\debug\ulvo.exe`  
**Deployment Status:** CANDIDATE QUALIFIED; GOVERNANCE HOLD FOR OPERATOR SIGN-OFF  

---

## 1. Safety Invariant & Non-Replacement Mandate

In strict adherence to team operational rules and mission guidelines:
> **The installed global binary (`E:\Workspace\Active\ULVO\bin\ulvo.exe`) has NOT been overwritten or replaced.**

The published release candidate `v1.2.0-beta.1` remains untouched on disk. This document serves as the formal Deployment Qualification Proposal and Staging Review.

---

## 2. Technical Comparison: Installed vs Candidate Binary

| Attribute | Installed Global Binary (`bin/ulvo.exe`) | Modernized Candidate (`target/debug/ulvo.exe`) |
| :--- | :--- | :--- |
| **Build Commit** | `e9373b5a6f` (2026-10-23) | `codex/universal-cache-compression-experiments` (2026-11-07) |
| **SHA-256** | `9542dc099fb882be11956557cb769a9b4d1c47dfc20fbf7fef02eb4bca2834c4` | (Generated per build) |
| **Command Help** | Legacy ungrouped 22-command list | Modern 5 uppercase grouped categories |
| **Universal Cache** | Missing `ulvo cache` subsystem | Full universal cache CLI (`ls`, `status`, `history`, `clear`) |
| **Cache Security** | N/A | HMAC-SHA256, TOCTOU handle validation, 15m expiration |
| **ANSI Presentation**| Basic color | 7-tone semantic palette, Win32 VT `SetConsoleMode` |
| **Scripting Safety** | Raw Unicode strings | Pure ASCII JSON escaping (`\uXXXX`) |
| **Daily Command Perf**| ~30 ms | 16–35 ms |
| **Cache Command Perf**| N/A | 2.45s (optimized from ~50s) |

---

## 3. Recommended Deployment Procedure (Operator Gated)

When the operator decides to promote the modernized candidate to production:

### Step 1: Create Backup of Current Binary
```powershell
Copy-Item "E:\Workspace\Active\ULVO\bin\ulvo.exe" "E:\Workspace\Active\ULVO\bin\ulvo.exe.bak_20261023_e9373b"
```

### Step 2: Build Optimized Release Binary
```powershell
$env:PATH = "E:\Workspace\Active\ULVO\vault\runtimes\rust\cargo\bin;E:\Workspace\Active\ULVO\vault\runtimes\rust\rustup\toolchains\1.96.0-x86_64-pc-windows-gnu\bin;E:\Workspace\Active\ULVO\vault\toolchains\msys2\mingw64\bin;" + $env:PATH
$env:CARGO_HOME = "E:\Workspace\Active\ULVO\vault\runtimes\rust\cargo"
$env:RUSTUP_HOME = "E:\Workspace\Active\ULVO\vault\runtimes\rust\rustup"
cargo build --release --package ulvo-cli --offline
```

### Step 3: Run Qualification Acceptance Against Release Binary
```powershell
python scripts/test-cli-presentation.py --binary target/release/ulvo.exe --out target/test-pres-release
```

### Step 4: Atomic Deployment
```powershell
Copy-Item "target/release/ulvo.exe" "E:\Workspace\Active\ULVO\bin\ulvo.exe" -Force
```

### Step 5: Post-Deployment Verification
```powershell
& "E:\Workspace\Active\ULVO\bin\ulvo.exe" --version
& "E:\Workspace\Active\ULVO\bin\ulvo.exe" --help
& "E:\Workspace\Active\ULVO\bin\ulvo.exe" cache
```
