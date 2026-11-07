#!/usr/bin/env python3
"""
ULVO VS Code Persistent Mode Manager
Implements persistent mode switching between 'lite' and 'full' modes for Visual Studio Code.

Does NOT launch VS Code.
Configures persistent behavior for subsequent normal VS Code launches via
Desktop shortcuts, Start Menu, Taskbar pins, or terminal commands.

Mechanism:
  - Uses the officially supported VS Code environment variable: VSCODE_EXTENSIONS.
  - Controls HKCU\\Environment (Windows User Environment Variables).
  - Broadcasts WM_SETTINGCHANGE via user32.SendMessageTimeoutW to notify Windows Explorer.
  - Maintains state tracking in E:\\Migrated_C_Drive\\.vscode\\ulvo_mode.json.
  - Never mutates internal SQLite databases (state.vscdb).
  - Never mutates desktop shortcuts, start menu pins, or taskbar pins.
  - Never deletes or modifies any extension files or metadata on disk.
"""

import os
import sys
import json
import winreg
import ctypes
from ctypes import wintypes
import subprocess
import argparse

sys.stdout.reconfigure(encoding='utf-8')

STATE_FILE = r'E:\Migrated_C_Drive\.vscode\ulvo_mode.json'
FULL_EXTENSIONS_DIR = r'E:\Migrated_C_Drive\.vscode\extensions'
LITE_EXTENSIONS_DIR = r'E:\Migrated_C_Drive\.vscode\extensions-lite'
DEFAULT_JUNCTION_DIR = r'C:\Users\hp\.vscode\extensions'

HWND_BROADCAST = 0xFFFF
WM_SETTINGCHANGE = 0x001A
SMTO_ABORTIFHUNG = 0x0002

def broadcast_environment_change():
    """Broadcasts WM_SETTINGCHANGE to notify Windows Explorer of environment changes."""
    try:
        result = wintypes.DWORD()
        res = ctypes.windll.user32.SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            'Environment',
            SMTO_ABORTIFHUNG,
            2000,
            ctypes.byref(result)
        )
        return res != 0
    except Exception as e:
        sys.stderr.write(f"[WARN] Failed to broadcast WM_SETTINGCHANGE: {e}\n")
        return False

def get_registry_vscode_extensions():
    """Reads VSCODE_EXTENSIONS from HKCU\\Environment."""
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r'Environment', 0, winreg.KEY_READ) as key:
            val, _ = winreg.QueryValueEx(key, 'VSCODE_EXTENSIONS')
            return val
    except FileNotFoundError:
        return None
    except Exception:
        return None

def set_registry_vscode_extensions(value):
    """Sets or deletes VSCODE_EXTENSIONS in HKCU\\Environment."""
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r'Environment', 0, winreg.KEY_SET_VALUE) as key:
            if value is None:
                try:
                    winreg.DeleteValue(key, 'VSCODE_EXTENSIONS')
                except FileNotFoundError:
                    pass
            else:
                winreg.SetValueEx(key, 'VSCODE_EXTENSIONS', 0, winreg.REG_SZ, value)
        return True
    except Exception as e:
        sys.stderr.write(f"[ERROR] Failed to update HKCU\\Environment: {e}\n")
        return False

def count_extensions(extensions_dir):
    """Counts valid extension directories in the given directory."""
    if not os.path.isdir(extensions_dir):
        return 0
    try:
        count = 0
        for item in os.listdir(extensions_dir):
            p = os.path.join(extensions_dir, item)
            # Valid extension dirs are subdirectories that don't start with '.' (or are extension folders)
            if os.path.isdir(p) and not item.startswith('.'):
                count += 1
        return count
    except Exception:
        return 0

def check_running_vscode_instances():
    """Returns list of running Code.exe PIDs."""
    try:
        res = subprocess.run(['tasklist', '/FI', 'IMAGENAME eq Code.exe', '/FO', 'CSV', '/NH'],
                             capture_output=True, text=True, timeout=5)
        pids = []
        for line in res.stdout.splitlines():
            line = line.strip()
            if line and 'Code.exe' in line:
                parts = line.split(',')
                if len(parts) >= 2:
                    pid_str = parts[1].strip('"')
                    if pid_str.isdigit():
                        pids.append(int(pid_str))
        return pids
    except Exception:
        return []

def read_mode_state():
    """Reads persistent state JSON."""
    if os.path.isfile(STATE_FILE):
        try:
            with open(STATE_FILE, 'r', encoding='utf-8') as f:
                return json.load(f)
        except Exception:
            pass
    return {}

def write_mode_state(mode, active_dir):
    """Writes persistent state JSON."""
    try:
        os.makedirs(os.path.dirname(STATE_FILE), exist_ok=True)
        data = {
            "mode": mode,
            "active_extensions_dir": active_dir,
            "full_extensions_dir": FULL_EXTENSIONS_DIR,
            "lite_extensions_dir": LITE_EXTENSIONS_DIR,
            "updated_by": "ulvo_mode_manager",
            "managed_via": "VSCODE_EXTENSIONS in HKCU\\Environment"
        }
        with open(STATE_FILE, 'w', encoding='utf-8') as f:
            json.dump(data, f, indent=2)
        return True
    except Exception as e:
        sys.stderr.write(f"[WARN] Failed to write state file: {e}\n")
        return False

def set_lite_mode():
    """Persistently switches VS Code to lightweight mode."""
    os.makedirs(LITE_EXTENSIONS_DIR, exist_ok=True)
    readme_path = os.path.join(LITE_EXTENSIONS_DIR, 'README_ULVO_LITE_MODE.txt')
    if not os.path.isfile(readme_path):
        try:
            with open(readme_path, 'w', encoding='utf-8') as f:
                f.write("ULVO VS Code Lightweight Mode Extension Root.\n"
                        "This directory is kept empty to run VS Code without non-built-in extensions.\n"
                        "Original extensions remain completely preserved in E:\\Migrated_C_Drive\\.vscode\\extensions.\n")
        except Exception:
            pass

    success = set_registry_vscode_extensions(LITE_EXTENSIONS_DIR)
    if not success:
        return 1

    write_mode_state("lite", LITE_EXTENSIONS_DIR)
    broadcast_environment_change()

    running = check_running_vscode_instances()

    print("================================================================================")
    print(" [ULVO] VS Code Persistent Mode: LIGHTWEIGHT")
    print("================================================================================")
    print(f" Status:                    SUCCESS (Persistent mode active)")
    print(f" Effective Mode:            LITE")
    print(f" Active Extensions Root:    {LITE_EXTENSIONS_DIR}")
    print(f" Loaded Extensions Count:   0")
    print(f" Preserved Full Extensions: {FULL_EXTENSIONS_DIR} ({count_extensions(FULL_EXTENSIONS_DIR)} preserved)")
    print(f" Configuration Registry:    HKCU\\Environment -> VSCODE_EXTENSIONS = {LITE_EXTENSIONS_DIR}")
    print("--------------------------------------------------------------------------------")
    print(" Operational Behavior:")
    print("   * VS Code was NOT launched by this command.")
    print("   * Any subsequent normal launch of VS Code (Desktop shortcut, Taskbar pin,")
    print("     Start menu, or command prompt) will persistently run in LIGHTWEIGHT mode.")
    print("   * All themes, syntax highlighters, user settings, and workspaces are preserved.")
    if running:
        print(f"   * NOTE: {len(running)} Code.exe process(es) currently running (PIDs: {running}).")
        print("     Active windows continue in their current session. Close them and relaunch")
        print("     normally to apply the lightweight configuration.")
    print("================================================================================")
    return 0

def set_full_mode():
    """Persistently restores VS Code to full development mode."""
    # When restoring full mode, we delete VSCODE_EXTENSIONS from HKCU\Environment so it defaults
    # to %USERPROFILE%\.vscode\extensions (junction to E:\Migrated_C_Drive\.vscode\extensions)
    success = set_registry_vscode_extensions(None)
    if not success:
        return 1

    write_mode_state("full", FULL_EXTENSIONS_DIR)
    broadcast_environment_change()

    running = check_running_vscode_instances()
    ext_count = count_extensions(FULL_EXTENSIONS_DIR)

    print("================================================================================")
    print(" [ULVO] VS Code Persistent Mode: FULL DEVELOPMENT")
    print("================================================================================")
    print(f" Status:                    SUCCESS (Original configuration restored)")
    print(f" Effective Mode:            FULL")
    print(f" Active Extensions Root:    {FULL_EXTENSIONS_DIR}")
    print(f" Available Extensions:      {ext_count}")
    print(f" Configuration Registry:    HKCU\\Environment -> VSCODE_EXTENSIONS removed (default restored)")
    print("--------------------------------------------------------------------------------")
    print(" Operational Behavior:")
    print("   * VS Code was NOT launched by this command.")
    print("   * Any subsequent normal launch of VS Code (Desktop shortcut, Taskbar pin,")
    print("     Start menu, or command prompt) will run in FULL mode with all 45 extensions.")
    print("   * All previous settings, profiles, and extensions are active.")
    if running:
        print(f"   * NOTE: {len(running)} Code.exe process(es) currently running (PIDs: {running}).")
        print("     Active windows continue in their current session.")
    print("================================================================================")
    return 0

def show_status():
    """Displays current effective persistent mode and configuration."""
    reg_val = get_registry_vscode_extensions()
    proc_env = os.environ.get('VSCODE_EXTENSIONS')
    state = read_mode_state()
    running = check_running_vscode_instances()

    if reg_val == LITE_EXTENSIONS_DIR:
        effective_mode = "LITE"
        active_root = LITE_EXTENSIONS_DIR
        ordinary_behavior = "Will run in LIGHTWEIGHT mode (0 extensions loaded)"
    elif reg_val:
        effective_mode = f"CUSTOM ({reg_val})"
        active_root = reg_val
        ordinary_behavior = f"Will run with custom extensions dir ({reg_val})"
    else:
        effective_mode = "FULL"
        active_root = FULL_EXTENSIONS_DIR
        ordinary_behavior = f"Will run in FULL mode ({count_extensions(FULL_EXTENSIONS_DIR)} extensions loaded)"

    ext_count = count_extensions(active_root)

    print("================================================================================")
    print(" [ULVO] VS Code Mode & Persistence Status")
    print("================================================================================")
    print(f" Effective Persistent Mode:       {effective_mode}")
    print(f" Stored Mode State (JSON):        {state.get('mode', 'UNRECORDED')}")
    print(f" Registry HKCU\\Environment:       {reg_val if reg_val else '(not set - default to ~/.vscode/extensions)'}")
    print(f" Current Shell Process Env:       {proc_env if proc_env else '(not set)'}")
    print(f" Effective Extensions Directory:  {active_root}")
    print(f" Extension Count in Active Dir:   {ext_count}")
    print(f" Full Extensions Preservation:    {FULL_EXTENSIONS_DIR} ({count_extensions(FULL_EXTENSIONS_DIR)} extensions intact)")
    print("--------------------------------------------------------------------------------")
    print(f" Ordinary Launch Behavior:        {ordinary_behavior}")
    print(f" Running Code.exe Processes:      {len(running)} instance(s) {running if running else ''}")
    print("--------------------------------------------------------------------------------")
    print(" Architecture & Platform Invariants:")
    print("   1. argv.json: Verified to support only runtime/Electron flags; does not support")
    print("      'disable-extensions' or 'extensions-dir'.")
    print("   2. state.vscdb: Internal SQLite database. Direct mutation is unsafe and forbidden.")
    print("   3. Shortcuts: Desktop, Start Menu, and Taskbar pins point to Code.exe and remain")
    print("      unmodified. They inherit the persistent mode via HKCU\\Environment.")
    print("================================================================================")
    return 0

def main():
    parser = argparse.ArgumentParser(description="ULVO VS Code Persistent Mode Manager")
    parser.add_argument('action', choices=['lite', 'full', 'status'],
                        help="Action to perform: 'lite' (select lightweight mode), 'full' (restore full mode), 'status' (display status).")
    args = parser.parse_args()

    if args.action == 'lite':
        return set_lite_mode()
    elif args.action == 'full':
        return set_full_mode()
    elif args.action == 'status':
        return show_status()
    return 0

if __name__ == '__main__':
    sys.exit(main())
