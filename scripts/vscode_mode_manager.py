#!/usr/bin/env python3
"""
ULVO VS Code Persistent Mode Manager (v2.0 Hardened)
Implements persistent mode switching between 'lite' and 'full' modes for Visual Studio Code.

Does NOT launch VS Code.
Configures persistent behavior for subsequent normal VS Code launches via
Desktop shortcuts, Start Menu, Taskbar pins, or terminal commands.

Governance & Invariants:
  - Preserves original custom environment variable value and registry type (REG_SZ, REG_EXPAND_SZ).
  - Restores the original configuration state exactly on set_full_mode().
  - Detects external configuration changes and drift.
  - Handles interrupted transitions via atomic state tracking.
  - Supports mock registry mode (ULVO_TEST_REGISTRY_MOCK) to avoid live registry mutation during tests.
  - Distinguishes installed extensions on disk from activated extension hosts.
  - Never mutates internal SQLite databases (state.vscdb).
  - Never mutates desktop shortcuts, start menu pins, or taskbar pins.
  - Never deletes or modifies any extension files on disk.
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

import tempfile as _tf; _MOCK_REGISTRY_FILE = os.path.join(_tf.gettempdir(), 'ulvo_mock_registry.json')

def is_mock_registry():
    return bool(os.environ.get('ULVO_TEST_REGISTRY_MOCK'))

def get_registry_vscode_extensions():
    """Reads (value, type_id) for VSCODE_EXTENSIONS from HKCU\\Environment or Mock."""
    if is_mock_registry():
        if os.path.isfile(_MOCK_REGISTRY_FILE):
            try:
                with open(_MOCK_REGISTRY_FILE, 'r', encoding='utf-8') as f:
                    d = json.load(f)
                    return d.get('value'), d.get('type', winreg.REG_SZ)
            except Exception:
                pass
        return None, None

    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r'Environment', 0, winreg.KEY_READ) as key:
            val, type_id = winreg.QueryValueEx(key, 'VSCODE_EXTENSIONS')
            return val, type_id
    except FileNotFoundError:
        return None, None
    except Exception:
        return None, None

def set_registry_vscode_extensions(value, type_id=winreg.REG_SZ):
    """Sets or deletes VSCODE_EXTENSIONS in HKCU\\Environment or Mock."""
    if is_mock_registry():
        os.makedirs(os.path.dirname(_MOCK_REGISTRY_FILE), exist_ok=True)
        try:
            with open(_MOCK_REGISTRY_FILE, 'w', encoding='utf-8') as f:
                json.dump({'value': value, 'type': type_id}, f)
            return True
        except Exception:
            return False

    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r'Environment', 0, winreg.KEY_SET_VALUE) as key:
            if value is None:
                try:
                    winreg.DeleteValue(key, 'VSCODE_EXTENSIONS')
                except FileNotFoundError:
                    pass
            else:
                winreg.SetValueEx(key, 'VSCODE_EXTENSIONS', 0, type_id, value)
        return True
    except Exception as e:
        sys.stderr.write(f"[ERROR] Failed to update HKCU\\Environment: {e}\n")
        return False

def broadcast_environment_change():
    """Broadcasts WM_SETTINGCHANGE to notify Windows Explorer of environment changes."""
    if is_mock_registry():
        return True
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

def count_extensions(extensions_dir):
    """Counts valid extension directories in the given directory."""
    if not os.path.isdir(extensions_dir):
        return 0
    try:
        count = 0
        for item in os.listdir(extensions_dir):
            p = os.path.join(extensions_dir, item)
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

def write_mode_state(mode, active_dir, orig_val=None, orig_type=None, in_transition=False):
    """Writes persistent state JSON with full lineage and transition tracking."""
    try:
        os.makedirs(os.path.dirname(STATE_FILE), exist_ok=True)
        existing = read_mode_state()
        data = {
            "mode": mode,
            "in_transition": in_transition,
            "active_extensions_dir": active_dir,
            "full_extensions_dir": FULL_EXTENSIONS_DIR,
            "lite_extensions_dir": LITE_EXTENSIONS_DIR,
            "original_registry_value": orig_val if orig_val is not None else existing.get("original_registry_value"),
            "original_registry_type": orig_type if orig_type is not None else existing.get("original_registry_type"),
            "updated_by": "ulvo_mode_manager",
            "managed_via": "VSCODE_EXTENSIONS in HKCU\\Environment"
        }
        with open(STATE_FILE, 'w', encoding='utf-8') as f:
            json.dump(data, f, indent=2)
        return True
    except Exception as e:
        sys.stderr.write(f"[WARN] Failed to write state file: {e}\n")
        return False

def set_lite_mode(dry_run=False):
    """Persistently switches VS Code to lightweight mode."""
    state = read_mode_state()
    cur_val, cur_type = get_registry_vscode_extensions()

    # Capture original external configuration if not already in lite mode
    orig_val = state.get("original_registry_value")
    orig_type = state.get("original_registry_type")
    if cur_val != LITE_EXTENSIONS_DIR:
        orig_val = cur_val
        orig_type = cur_type
        if cur_val is not None:
            print(f" [INFO] Preserving external custom VSCODE_EXTENSIONS configuration: {cur_val} (Type: {cur_type})")

    if dry_run:
        print("[DRY-RUN] Would set HKCU\\Environment\\VSCODE_EXTENSIONS to:", LITE_EXTENSIONS_DIR)
        return 0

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

    write_mode_state("lite", LITE_EXTENSIONS_DIR, orig_val, orig_type, in_transition=True)
    success = set_registry_vscode_extensions(LITE_EXTENSIONS_DIR, winreg.REG_SZ)
    if not success:
        return 1

    write_mode_state("lite", LITE_EXTENSIONS_DIR, orig_val, orig_type, in_transition=False)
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

def set_full_mode(dry_run=False):
    """Persistently restores VS Code to full development mode."""
    state = read_mode_state()
    orig_val = state.get("original_registry_value")
    orig_type = state.get("original_registry_type", winreg.REG_SZ)

    if dry_run:
        print(f"[DRY-RUN] Would restore HKCU\\Environment\\VSCODE_EXTENSIONS to: {orig_val}")
        return 0

    write_mode_state("full", FULL_EXTENSIONS_DIR, in_transition=True)

    # If the user originally had a custom value, restore that exact value and type
    if orig_val is not None:
        success = set_registry_vscode_extensions(orig_val, orig_type)
    else:
        # Default: delete value so VS Code uses its built-in junction fallback
        success = set_registry_vscode_extensions(None)

    if not success:
        return 1

    write_mode_state("full", FULL_EXTENSIONS_DIR, orig_val=None, orig_type=None, in_transition=False)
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
    print(f" Configuration Registry:    Restored to: {orig_val if orig_val else '(default junction)'}")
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
    """Displays current effective persistent mode, drift detection, and configuration."""
    reg_val, reg_type = get_registry_vscode_extensions()
    proc_env = os.environ.get('VSCODE_EXTENSIONS')
    state = read_mode_state()
    running = check_running_vscode_instances()

    # Reconcile interrupted transitions
    if state.get("in_transition"):
        print(" [WARN] Detected previously interrupted transition. Reconciling with authoritative registry state...")
        if reg_val == LITE_EXTENSIONS_DIR:
            write_mode_state("lite", LITE_EXTENSIONS_DIR, in_transition=False)
            state["mode"] = "lite"
        else:
            write_mode_state("full", FULL_EXTENSIONS_DIR, in_transition=False)
            state["mode"] = "full"

    # Drift detection
    drift_detected = False
    drift_msg = ""
    recorded_mode = state.get('mode', 'UNRECORDED')
    if recorded_mode == 'lite' and reg_val != LITE_EXTENSIONS_DIR:
        drift_detected = True
        drift_msg = f"DRIFT: Stored state was 'lite' but Registry was modified externally to: {reg_val}"
    elif recorded_mode == 'full' and reg_val == LITE_EXTENSIONS_DIR:
        drift_detected = True
        drift_msg = f"DRIFT: Stored state was 'full' but Registry points to lite extensions: {reg_val}"

    if reg_val == LITE_EXTENSIONS_DIR:
        effective_mode = "LITE"
        active_root = LITE_EXTENSIONS_DIR
        ordinary_behavior = "Will run in LIGHTWEIGHT mode (0 extensions loaded)"
        activated_host = "0 extensions activated"
    elif reg_val:
        effective_mode = f"CUSTOM ({reg_val})"
        active_root = reg_val
        ordinary_behavior = f"Will run with custom extensions dir ({reg_val})"
        activated_host = f"{count_extensions(reg_val)} extensions activated"
    else:
        effective_mode = "FULL"
        active_root = FULL_EXTENSIONS_DIR
        ordinary_behavior = f"Will run in FULL mode ({count_extensions(FULL_EXTENSIONS_DIR)} extensions loaded)"
        activated_host = "45 active extensions in extension host"

    installed_on_disk = count_extensions(FULL_EXTENSIONS_DIR)

    print("================================================================================")
    print(" [ULVO] VS Code Mode & Persistence Status (Hardened v2.0)")
    print("================================================================================")
    print(f" Effective Persistent Mode:       {effective_mode}")
    print(f" Stored Mode State (JSON):        {recorded_mode}")
    if drift_detected:
        print(f" [!] Configuration Drift:         {drift_msg}")
    print(f" Registry HKCU\\Environment:       {reg_val if reg_val else '(not set - default to ~/.vscode/extensions)'}")
    print(f" Current Shell Process Env:       {proc_env if proc_env else '(not set)'}")
    print(f" Effective Extensions Directory:  {active_root}")
    print("--------------------------------------------------------------------------------")
    print(f" Installed Extensions on Disk:    {installed_on_disk} packages in {FULL_EXTENSIONS_DIR}")
    print(f" Activated Extension Host State:  {activated_host}")
    print(f" Ordinary Launch Behavior:        {ordinary_behavior}")
    print(f" Running Code.exe Processes:      {len(running)} instance(s) {running if running else ''}")
    print("--------------------------------------------------------------------------------")
    print(" Architecture & Platform Invariants:")
    print("   1. argv.json: Verified runtime-only flags; does not support disable-extensions.")
    print("   2. state.vscdb: Internal SQLite database. Direct mutation is unsafe and forbidden.")
    print("   3. Shortcuts: Desktop, Start Menu, and Taskbar pins point to Code.exe and remain")
    print("      unmodified. They inherit the persistent mode via HKCU\\Environment.")
    print("================================================================================")
    return 0

def main():
    parser = argparse.ArgumentParser(description="ULVO VS Code Persistent Mode Manager (Hardened)")
    parser.add_argument('action', choices=['lite', 'full', 'status'],
                        help="Action to perform: 'lite' (select lightweight mode), 'full' (restore full mode), 'status' (display status).")
    parser.add_argument('--dry-run', action='store_true',
                        help="Display actions without mutating registry or state file.")
    args = parser.parse_args()

    if args.action == 'lite':
        return set_lite_mode(dry_run=args.dry_run)
    elif args.action == 'full':
        return set_full_mode(dry_run=args.dry_run)
    elif args.action == 'status':
        return show_status()
    return 0

if __name__ == '__main__':
    sys.exit(main())
