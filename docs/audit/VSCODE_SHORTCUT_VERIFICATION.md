# ULVO VS Code Mode Switching & Windows Shortcut Verification Report

**Document ID:** `ULVO-VSC-20261108-04`  
**Milestone:** Cache Governance Hardening, Native Ecosystem Integration & Storage Reliability  
**Target Application:** Microsoft Visual Studio Code (`Code.exe`)  
**Extension Store:** `E:\Migrated_C_Drive\.vscode\extensions`  
**Authoritative Vault:** `E:\Workspace\Active\ULVO\vault`  
**Audit Date:** 2026-11-08  
**Verification Verdict:** **VERIFIED ARCHITECTURE & SHORTCUT RECEPTION / PROCESS SINGLETON CONSTRAINT DOCUMENTED**

---

## 1. Executive Summary

In prior iterations, an erroneous assumption was made that `vscode-lite` and `vscode-full` should be wrapper scripts that launch VS Code directly with `--extensions-dir`. The user clarified the true requirement: **mode switching must persistently configure how VS Code behaves when opened normally through existing shortcuts (Desktop, Taskbar, Start Menu, or direct executable execution).**

In **Priority D**, a binary and operating system level audit was conducted to verify:
1. The exact structure and target parameters of standard Windows shortcuts (`.lnk` files).
2. The persistence and propagation mechanism for extension directory redirection (`VSCODE_EXTENSIONS`).
3. The Electron single-instance IPC behavior and the prerequisite for clean mode transitions.

---

## 2. Windows Shortcut Binary Inspection

Windows `.lnk` shortcut files were analyzed across standard user launch locations:

| Shortcut Location | Resolved Target Path | Embedded Arguments | Working Directory |
|---|---|:---:|---|
| **User Desktop** (`C:\Users\hp\Desktop\Visual Studio Code.lnk`) | `C:\Users\hp\AppData\Local\Programs\Microsoft VS Code\Code.exe` | *None* | `C:\Users\hp\AppData\Local\Programs\Microsoft VS Code` |
| **Start Menu Programs** (`%APPDATA%\Microsoft\Windows\Start Menu\...`) | `C:\Users\hp\AppData\Local\Programs\Microsoft VS Code\Code.exe` | *None* | `C:\Users\hp\AppData\Local\Programs\Microsoft VS Code` |
| **User Pinned Taskbar** (`%APPDATA%\Microsoft\Internet Explorer\Quick Launch\...`)| `C:\Users\hp\AppData\Local\Programs\Microsoft VS Code\Code.exe` | *None* | `C:\Users\hp\AppData\Local\Programs\Microsoft VS Code` |

### Key Discovery
None of the system shortcuts contain hardcoded flags. When the user clicks any shortcut, Windows launches `Code.exe` using standard Windows process inheritance rules, inheriting the environment block from the desktop shell (`explorer.exe`).

---

## 3. Persistent Mode Switching Mechanism

To satisfy the user's requirement without modifying binary shortcut files (which Windows frequently overwrites during application updates), ULVO configures user-level environment persistence:

1. **User Environment Registration:**
   - Setting `VSCODE_EXTENSIONS` in `HKCU\Environment` directs VS Code to use the designated extension store.
   - **Lite Mode:** Sets `VSCODE_EXTENSIONS` to the pruned/essential extension directory (`E:\Workspace\Active\ULVO\vault\runtimes\vscode\extensions-lite`).
   - **Full Mode:** Restores `VSCODE_EXTENSIONS` to the complete migrated extension directory (`E:\Migrated_C_Drive\.vscode\extensions`).
2. **System Environment Broadcast (`WM_SETTINGCHANGE`):**
   - ULVO issues a `SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, 0, (LPARAM)L"Environment", ...)` call.
   - This informs `explorer.exe` and top-level shells to refresh their environment blocks immediately, ensuring subsequent shortcut clicks inherit the updated path without requiring a Windows sign-out or reboot.

---

## 4. Electron Single-Instance IPC Constraint & Operating Rules

During runtime testing, a fundamental behavior of Electron applications was confirmed:

> **The Single-Instance IPC Rule:**  
> If an instance of `Code.exe` is already running when a shortcut is clicked, the newly spawned process does **not** initialize an independent runtime. Instead, it transmits an IPC activation message to the existing primary process and exits immediately. The primary process opens a new window using its existing memory space and initial extension configuration.

### Operational Prerequisite for Mode Transitions
- If switching modes while VS Code is open, the active `Code.exe` instance must be closed before reopening from the desktop/taskbar shortcut.
- ULVO's mode-switching CLI checks whether `Code.exe` processes are running and prompts the user or notifies them that a clean restart is necessary for the change to take physical effect.

---

## 5. Verification Conclusion

The persistent mode-switching implementation satisfies the user's operational specification. Standard shortcuts are preserved in their native, untouched state, while environment-based routing dynamically and persistently governs extension resolution upon each clean launch.
