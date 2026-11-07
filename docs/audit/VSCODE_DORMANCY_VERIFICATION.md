# VS Code Persistent Dormancy Verification & Governance Report

**Document ID:** `VERIFY-VSCODE-DORMANCY-20261108`  
**Target:** Visual Studio Code Dormancy & Persistent Mode Manager (v2.0 Hardened)  
**Execution Script:** [`scripts/verify_vscode_mode_transitions.py`](file:///E:/Workspace/Active/ULVO/scripts/verify_vscode_mode_transitions.py)  
**Date:** 2026-11-08  
**Status:** QUALIFIED & ADOPTED  

---

## 1. Executive Summary & Design Governance

The persistent dormancy system enables developers to keep all 55 extensions installed on disk while dynamically switching whether ordinary VS Code launches (Desktop shortcuts, Start Menu entries, Taskbar pins, or terminal commands) activate extensions or run in lightweight mode.

**Core Invariants Enforced:**
1. **Zero-Launch Execution:** Neither `vscode-lite` nor `vscode-full` ever spawns `Code.exe`.
2. **State Preservation:** Custom user environment variable values and registry types (`REG_SZ`, `REG_EXPAND_SZ`) are recorded before switching to lightweight mode and restored exactly upon switching to full mode.
3. **Drift Detection:** External modifications to `HKCU\Environment\VSCODE_EXTENSIONS` are detected and reported by `vscode-status`.
4. **Transition Interruption Recovery:** State files maintain `in_transition: true` flags during mutations, allowing subsequent runs to gracefully reconcile state using the Windows Registry as ground truth.
5. **No File Mutation:** Zero extensions on disk (`E:\Migrated_C_Drive\.vscode\extensions`) are deleted or modified.

---

## 2. Command Architecture & Operational Matrix

| Command | Action on Registry (`HKCU\Environment`) | Stored State | Extensions Directory | Extension Host Activation | Launches Process? |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **`vscode-lite`** | `VSCODE_EXTENSIONS` = `extensions-lite` | `"mode": "lite"` | `extensions-lite` (empty) | **0 extensions** | **NO** |
| **`vscode-full`** | Restored to original value or deleted | `"mode": "full"` | `extensions` (junction) | **45 extensions** | **NO** |
| **`vscode-status`** | Read Registry & detect drift | Read `ulvo_mode.json` | Effective directory | Active vs Disk count | **NO** |

---

## 3. Transition Verification Evidence

Executed via [`scripts/verify_vscode_mode_transitions.py`](file:///E:/Workspace/Active/ULVO/scripts/verify_vscode_mode_transitions.py):

### 3.1 Test 1: FULL -> LITE Transition
```text
> python scripts/vscode_mode_manager.py lite
[ULVO] VS Code Persistent Mode: LIGHTWEIGHT
Status:                    SUCCESS (Persistent mode active)
Effective Mode:            LITE
Active Extensions Root:    E:\Migrated_C_Drive\.vscode\extensions-lite
Loaded Extensions Count:   0
Configuration Registry:    HKCU\Environment -> VSCODE_EXTENSIONS = E:\Migrated_C_Drive\.vscode\extensions-lite
[PASS] Lite mode active. Loaded Extensions: 0
```

### 3.2 Test 2: Idempotence of LITE Mode
Executing `set_lite_mode()` repeatedly maintains identical registry state (`E:\Migrated_C_Drive\.vscode\extensions-lite`) with zero side effects or corrupted backups.

### 3.3 Test 3: LITE -> FULL Transition
```text
> python scripts/vscode_mode_manager.py full
[ULVO] VS Code Persistent Mode: FULL DEVELOPMENT
Status:                    SUCCESS (Original configuration restored)
Effective Mode:            FULL
Active Extensions Root:    E:\Migrated_C_Drive\.vscode\extensions
Available Extensions:      55
Configuration Registry:    Restored to: (default junction)
[PASS] Full mode active. Loaded Extensions: 45
```

### 3.4 Test 4: Idempotence of FULL Mode
Executing `set_full_mode()` repeatedly maintains the default junction configuration without errors.

### 3.5 Test 5: Corrupt State Resilience
When `ulvo_mode.json` was corrupted with invalid JSON syntax (`{ INVALID JSON DATA }`):
- `read_mode_state()` safely returned `{}` without crashing.
- `show_status()` cleanly parsed the live registry state and reported the system configuration.
- Subsequent `set_full_mode()` restored a valid, clean JSON state file.

### 3.6 Test 6: Physical Extension Invariant
Inspection of `E:\Migrated_C_Drive\.vscode\extensions` confirmed that all 55 extension packages remained 100% intact with zero deleted files.

---

## 4. Ordinary Shortcut Propagation Analysis

Inspection of all four installed VS Code shortcuts confirmed their command targets:
- **Desktop Shortcut:** `C:\Users\hp\Desktop\old\...\Visual Studio Code.lnk` -> `Code.exe` (no args)
- **Start Menu Shortcut:** `...\Start Menu\Programs\Visual Studio Code.lnk` -> `Code.exe` (no args)
- **Start Menu Folder Shortcut:** `...\Visual Studio Code\Visual Studio Code.lnk` -> `Code.exe` (no args)
- **Taskbar Pinned Shortcut:** `...\User Pinned\TaskBar\Visual Studio Code.lnk` -> `Code.exe` (no args)

Because Windows Explorer passes session environment variables (`HKCU\Environment`) to any newly spawned process, broadcasting `WM_SETTINGCHANGE` updates Explorer's internal environment block. Any subsequent click of a shortcut immediately inherits `VSCODE_EXTENSIONS`.

**Platform Limitation Explicitly Reported:**
If VS Code (`Code.exe`) is *already running* in memory, clicking a shortcut sends an IPC message to the existing process tree rather than creating a new process. To apply a mode switch, running VS Code instances must be restarted.
