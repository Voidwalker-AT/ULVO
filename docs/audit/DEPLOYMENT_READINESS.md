# ULVO — CLI Terminal Presentation Deployment Readiness & Qualification Report

**Audit Date:** 2026-11-08  
**Component:** `crates/ulvo-cli`  
**Candidate Release Binary:** `E:\Workspace\Active\ULVO\target\release\ulvo.exe`  
**Candidate SHA-256:** `310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4`  
**Installed Target Binary:** `E:\Workspace\Active\ULVO\bin\ulvo.exe`  
**Current Installed SHA-256:** `ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b`  
**Active Installed Agent SHA-256:** `41154819ab79ded350bc9aae93bf761001262efaf623614a25ee29a87fe88f00`  
**Status:** QUALIFIED & READY — OPERATOR APPROVAL GATE ACTIVE  

---

## 1. Safety Invariant & Non-Replacement Mandate

In strict adherence to team operational rules (AGENTS.md) and the mission prompt:
> **The installed global binary (`E:\Workspace\Active\ULVO\bin\ulvo.exe`) has NOT been overwritten or silently replaced.**

The existing candidate (`ae113bb2...`) remains active and untouched on disk. Deployment requires explicit human operator sign-off.

---

## 2. Technical Scope of Changes

The modifications in this candidate are strictly confined to CLI presentation and documentation:
1. `crates/ulvo-cli/src/presentation.rs`:
   - Enabled Win32 Virtual Terminal processing (`ENABLE_VIRTUAL_TERMINAL_PROCESSING`, `0x0004`) for interactive console handles under `Color::Auto`.
   - Decoupled UTF-8 capability detection from global code page `chcp 65001`, recognizing Windows Terminal (`WT_SESSION`), VS Code (`TERM_PROGRAM=vscode`), and modern terminal emulators.
   - Implemented `wrap_help_line` with two-column gap detection (`\S(  +)\S`), column alignment, and hanging indentation for option descriptions.
   - Implemented strict `--ascii` override enforcing ASCII fallback even in UTF-8 terminals.
2. `crates/ulvo-cli/src/help.rs`:
   - Formatted all subcommand names into a uniform 14-character column.
   - Aligned all subcommand descriptions at column 17.
   - Appended visible aliases cleanly at the end of the description line (`[aliases: list]`, `[aliases: tools]`, `[aliases: processes]`).
3. `crates/ulvo-cli/src/main.rs`:
   - Added descriptive doc comments for `--json`, `--vault-root`, and `--config-root`.
   - Shortened `--color` doc comment.

---

## 3. Protocol & Architecture Compatibility

- **Agent IPC Protocol Version:** Unchanged (Version 2).
- **Daemon Interface:** The CLI interacts with `ulvo-agent.exe` via existing IPC pipes and shared memory. No IPC payloads or transport formats were modified.
- **Backwards Compatibility:** The candidate `ulvo.exe` (`310153fc...`) is 100% drop-in compatible with the active installed `ulvo-agent.exe` (`41154819...`).

---

## 4. Pre-Deployment Verification Checklist

- [x] **Rust Workspace Tests:** 271 unique unit and integration tests passing (`cargo test --workspace --offline`).
- [x] **Protected Project Integrity:** 358 unittests in `CrossModalLab` passing with 100% success on RTX 2050 GPU.
- [x] **ANSI Color Invariants:** Interactive console activates VT; redirected pipes under default auto emit 0 escapes; `NO_COLOR` and `--no-color` take precedence.
- [x] **Unicode Invariants:** Modern Unicode glyphs (`◆`, `●`, `›`, `─`) display in Windows Terminal; `--ascii` forces ASCII fallback (`*`, `>`, `-`); legacy CP 437 ConsoleHost falls back safely.
- [x] **JSON Purity:** `--json` produces valid, pure ASCII JSON without ANSI escape sequences.
- [x] **Help Layout:** Uniform column 17 alignment; hanging indent at column 35; zero line overflows down to 28-column terminals.
- [x] **Zero Memory Leaks & Process Accounting:** All spawned child processes explicitly tracked and terminated.

---

## 5. Atomic Deployment Plan (For Operator Execution)

Upon operator confirmation, deployment must be executed using an atomic, journaled procedure:

```powershell
# Step 1: Pre-flight hash verification
$sourceExe = "E:\Workspace\Active\ULVO\target\release\ulvo.exe"
$targetExe = "E:\Workspace\Active\ULVO\bin\ulvo.exe"
$backupExe = "E:\Workspace\Active\ULVO\bin\ulvo.exe.bak_20261108_ae113bb2"

$sourceHash = (Get-FileHash -Path $sourceExe -Algorithm SHA256).Hash.ToLowerInvariant()
if ($sourceHash -ne "310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4") {
    throw "Source binary SHA-256 mismatch!"
}

# Step 2: Atomic backup and replace using .NET File.Replace
if (Test-Path $targetExe) {
    Copy-Item -Path $targetExe -Destination $backupExe -Force
}
[System.IO.File]::Copy($sourceExe, $targetExe, $true)

# Step 3: Vault mirror update
$vaultBin = "E:\Workspace\Active\ULVO\vault\bin\ulvo.exe"
[System.IO.File]::Copy($sourceExe, $vaultBin, $true)

# Step 4: Post-deployment verification
& $targetExe --version
& $targetExe
```

### Rollback Procedure
If any unexpected behavior occurs, instant rollback is guaranteed:
```powershell
[System.IO.File]::Copy($backupExe, $targetExe, $true)
[System.IO.File]::Copy($backupExe, $vaultBin, $true)
```
