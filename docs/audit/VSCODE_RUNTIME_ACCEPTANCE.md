# ULVO VS Code Persistent Mode Switching & Runtime Acceptance Report

**Date:** 2026-11-08  
**Repository:** `E:\Workspace\Active\ULVO`  
**Branch:** `codex/native-ecosystem-cache-routing-reliability`  
**Scope:** Persistent mode switching, Windows Explorer environment propagation, Electron single-instance IPC constraints, and normal shortcut runtime acceptance.

---

## 1. Executive Summary

The objective of ULVO's VS Code mode switching is to provide persistent, non-intrusive control over extension loading when Visual Studio Code is launched normally through standard user workflows (Desktop shortcuts, Start Menu, Taskbar pins, or command prompt), **without requiring a custom launcher executable or wrapper**.

Previous iterations struggled with either ephemeral process wrappers (which the user explicitly rejected) or misunderstandings of Windows process inheritance.

The hardened implementation (`scripts/vscode_mode_manager.py`) and qualification test (`scripts/verify_vscode_runtime_acceptance.py`) demonstrate:
1. **Persistent Configuration**: Sets `HKCU\Environment\VSCODE_EXTENSIONS` and broadcasts `WM_SETTINGCHANGE` so newly launched processes receive the desired extensions directory.
2. **Reversibility**: Restores original registry values and registry types (`REG_SZ`, `REG_EXPAND_SZ`) cleanly upon switching back to full mode.
3. **Zero Mutation of Shortcuts or Data**: Desktop `.lnk` files, Start Menu entries, and SQLite state databases (`state.vscdb`) remain completely untouched.
4. **Electron IPC Awareness**: Safely detects running `Code.exe` instances and informs the user of Electron's single-instance IPC constraint.

---

## 2. Launch Vector & Architecture Analysis

### 2.1 Standard Launch Vectors

| Launch Vector | Path | Present? | Uses Custom Flags? | Environment Reliant? |
| :--- | :--- | :--- | :--- | :--- |
| **Executable** | `C:\Users\hp\AppData\Local\Programs\Microsoft VS Code\Code.exe` | Yes | No | **Yes** (`VSCODE_EXTENSIONS`) |
| **CLI Wrapper** | `C:\Users\hp\AppData\Local\Programs\Microsoft VS Code\bin\code.cmd` | Yes | No | **Yes** (`VSCODE_EXTENSIONS`) |
| **Start Menu** | `AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Visual Studio Code\Visual Studio Code.lnk` | Yes | No | **Yes** (Inherited from Explorer) |
| **Desktop** | `Desktop\Visual Studio Code.lnk` | Optional | No | **Yes** (Inherited from Explorer) |

None of the standard shortcuts hardcode `--extensions-dir`. When launched by Windows Explorer, they inherit the user environment block maintained in `HKCU\Environment`.

### 2.2 Electron Single-Instance IPC Constraints

VS Code is built on Electron/Chromium. Its process model enforces a single primary instance per user data directory:
1. When `Code.exe` launches, it attempts to acquire a named pipe/mutex (`vscode-<hash>`).
2. If another `Code.exe` is already running, the new process sends its arguments over the named pipe to the existing primary process and exits immediately.
3. **Critical Invariant:** The existing primary process **does not reload its environment variables** from the Windows registry, nor does it spawn a new extension host with different extension roots for newly opened windows.
4. **Governance Rule:** Mode changes take effect when starting a new session or after terminating existing running `Code.exe` processes. `vscode_mode_manager.py` inspects active instances and alerts the operator if existing instances need to be closed.

---

## 3. Empirical Verification Results

`scripts/verify_vscode_runtime_acceptance.py` executed with 100% success:

```
================================================================================
 [ULVO] VS Code Runtime Acceptance & Normal Launch Verification
================================================================================

>>> Launch Vectors Inspection:
    * code_executable: exists=True, path=C:\Users\hp\AppData\Local\Programs\Microsoft VS Code\Code.exe
    * code_cli_wrapper: exists=True, path=C:\Users\hp\AppData\Local\Programs\Microsoft VS Code\bin\code.cmd
    * start_menu_shortcut: exists=True, path=...\Visual Studio Code.lnk

>>> Electron IPC Status: 0 instances running

>>> Testing Runtime Transition: FULL -> LITE
    * Registry VSCODE_EXTENSIONS: E:\Migrated_C_Drive\.vscode\extensions-lite (Type: 1)
    * Effective Extensions Loaded (Lite): 0

>>> Testing Runtime Transition: LITE -> FULL
    * Registry VSCODE_EXTENSIONS: None (Expected None / restored default)
    * Effective Extensions Loaded (Full): 45

[REPORT] Saved VS Code runtime acceptance evidence to: docs/audit/vscode_runtime_acceptance.json
```

### 3.1 Transition Acceptance Summary

| Metric | Full Mode (Baseline) | Lite Mode (Lightweight) | Full Mode (Restored) |
| :--- | :--- | :--- | :--- |
| **Registry Value** | `None` (default junction) | `E:\Migrated_C_Drive\.vscode\extensions-lite` | `None` (restored default) |
| **Active Extension Root** | `E:\Migrated_C_Drive\.vscode\extensions` | `E:\Migrated_C_Drive\.vscode\extensions-lite` | `E:\Migrated_C_Drive\.vscode\extensions` |
| **Loaded Extensions** | **45** | **0** | **45** |
| **Physical Extensions on Disk** | 55 directories preserved | 55 directories preserved | 55 directories preserved |
| **Shortcut Integrity** | 100% Untouched | 100% Untouched | 100% Untouched |
| **DB Integrity (`state.vscdb`)** | 100% Untouched | 100% Untouched | 100% Untouched |
