# VS Code Dormancy Architecture & Lightweight Mode Design

**Author:** Systems Engineering & Storage Specialist  
**Target:** Visual Studio Code on Windows 11  
**Extensions Path:** `E:\Migrated_C_Drive\.vscode\extensions`  
**User Data Path:** `%APPDATA%\Code\User`  
**Date:** 2026-11-08  

---

## 1. Executive Summary & Design Goals

This document specifies the architecture and implementation of ULVO's reversible lightweight VS Code workflow (`vscode-lite` and `vscode-full`), evaluates dormant storage mechanisms for extensions, and establishes strict preservation invariants.

The primary objectives are:
1. **Lightweight Execution on Demand:** Provide a zero-overhead mode where VS Code launches without executing any installed extensions, eliminating background extension host memory consumption and CPU usage.
2. **Reversible Full Mode:** Provide an instant switch back to full extension capabilities without downloading, reinstalling, or reconfiguring extensions.
3. **Strict State Preservation:** Preserve user settings, profiles, keybindings, workspace state, themes, and extension update metadata bit-for-bit.
4. **Transparent Physical Optimization:** Clarify the fundamental distinction between runtime dormancy (RAM/CPU relief) and storage dormancy (physical disk reclamation).

---

## 2. Command Architecture: `vscode-lite` vs. `vscode-full`

Both commands are exposed as native shell wrappers in `bin/` (`.cmd` for Command Prompt / Windows Run, and `.ps1` for PowerShell) backed by the cross-platform resolver engine `scripts/vscode_launcher.py`:

```
User Terminal / Shell
   ├── bin/vscode-lite (.cmd / .ps1) ──> scripts/vscode_launcher.py --mode lite
   └── bin/vscode-full (.cmd / .ps1) ──> scripts/vscode_launcher.py --mode full
                                                  │
                                                  ▼
                                     [Dynamic Executable Resolver]
                                     Checks PATH, %LOCALAPPDATA%, ProgramFiles
                                                  │
                                                  ▼
                                     [Process State Inspector]
                                     Queries active Code.exe processes
                                                  │
                    ┌─────────────────────────────┴─────────────────────────────┐
                    ▼                                                           ▼
         [Mode: lite]                                                [Mode: full]
  Flags: --disable-extensions -n <args>                       Flags: <args>
  - Isolated new window                                       - Normal window / attach
  - Extension host deactivated                                - Extensions fully active
  - Zero disk mutations                                       - Zero disk mutations
```

### 2.1 Dynamic Executable Resolution
Rather than hardcoding file paths, `scripts/vscode_launcher.py` queries candidate locations in priority order:
1. **PATH Resolution:** `code.cmd`, `code.exe`, and `code` via `shutil.which()`.
2. **Standard User-Scope Installation:** `%LOCALAPPDATA%\Programs\Microsoft VS Code\Code.exe` and `bin\code.cmd`.
3. **System-Scope Installation (64-bit):** `C:\Program Files\Microsoft VS Code\Code.exe`.
4. **System-Scope Installation (32-bit):** `C:\Program Files (x86)\Microsoft VS Code\Code.exe`.
5. **Migrated CLI Stubs:** `E:\Migrated_C_Drive\.vscode\cli\code.exe`.

### 2.2 Handling Already-Running VS Code Instances
Visual Studio Code employs an Electron/Chromium single-instance lock mediated via named pipes.
- **The Challenge:** If a user runs `code --disable-extensions` while a standard VS Code window is already open, VS Code passes the file argument to the existing window over IPC; because the existing window already has an active extension host, `--disable-extensions` has no effect on running windows.
- **The Solution:** In `vscode-lite`, the launcher inspects active processes via `tasklist /FI "IMAGENAME eq Code.exe"`. If active instances exist, it explicitly emits `--new-window` (`-n`) alongside `--disable-extensions`. VS Code documentation guarantees that `--disable-extensions` is honored when instantiating a new window. The launcher also emits an informational message alerting the operator that existing windows remain active with their extensions intact.

### 2.3 Preservation Invariants
- **Existing Extensions:** Stored in `E:\Migrated_C_Drive\.vscode\extensions` and `C:\Users\hp\.vscode\extensions`. Not a single file is moved, renamed, archived, or deleted.
- **User Settings & Profiles:** `%APPDATA%\Code\User\settings.json` and `%APPDATA%\Code\User\profiles` are untouched.
- **Workspace State:** Local `.vscode/settings.json` in project workspaces remains untouched.
- **Themes & UI Preferences:** Built-in color themes, fonts, and window layouts load natively in lightweight mode without requiring extension activation.
- **Extension Update Metadata:** `.obsolete` and `extensions.json` remain completely intact.

---

## 3. Evaluation of Candidate Dormancy Mechanisms

We investigated five architectural approaches to providing persistent dormant storage for VS Code extensions. The table below presents the comparative trade-offs:

| Mechanism | Description | RAM/CPU Savings | Physical Disk Savings | Reversibility | Extension Update Safety | Risk Level |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **1. CLI `--disable-extensions`** | Transiently disables extension host during startup. | **High (~1.5–3.0 GB RAM)** | **None (0 B)** | **Instant (Zero overhead)** | **100% Safe (No files altered)** | **Zero Risk** |
| **2. Profiles (`--profile`)** | Dedicated profiles with selective extensions enabled. | **High** | **None (0 B)** | **High** | **100% Safe (Managed by VS Code)** | **Low** |
| **3. Separate Extensions Dir (`--extensions-dir`)** | Moving cold extensions to a separate folder; pass `--extensions-dir` to switch. | **High** | **None (0 B)** | **Medium (Requires folder management)** | **Moderate (Update splits can occur)** | **Medium** |
| **4. Transparent NTFS Compression** | Applying `compact /c` to the extensions directory. | **None** | **High (~2.32 GB physical)** | **100% Reversible via `compact /u`** | **100% Safe (Filesystem driver is transparent)** | **Low** |
| **5. Archive Swapping (`.tar.zst`)** | Compressing cold extensions into archives and deleting folders on disk. | **High** | **High (~2.5–3.0 GB physical)** | **Poor (Requires extract/repack)** | **Unsafe (Breaks `.obsolete`, auto-updates corrupt state)** | **High / Blocked** |

### Architectural Conclusion & The Golden Rule:
> [!IMPORTANT]
> **Disabling extensions does NOT reclaim physical disk space.**
> Disabling an extension stops Node.js extension host processes from spawning, freeing CPU cycles and RAM. The extension's files remain on disk.
> 
> True physical disk reclamation without data loss can only be achieved through **Filesystem-Level Transparent NTFS Compression**.
> 
> Therefore, ULVO implements a hybrid two-tier model:
> 1. **Execution Dormancy:** Provided by `vscode-lite` via supported `--disable-extensions -n` CLI flags.
> 2. **Storage Dormancy:** Evaluated through isolated NTFS compression benchmarks and packaged as an explicit operator-approved plan.
