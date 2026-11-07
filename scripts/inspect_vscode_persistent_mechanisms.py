#!/usr/bin/env python3
"""
Forensic Investigation of VS Code Persistent Mechanisms
Inspects:
  1. VS Code installation, CLI, and argv.json capabilities
  2. Profiles in %APPDATA%/Code/User/profiles and default profile
  3. Existing Windows shortcuts (Desktop, Start Menu, Taskbar)
  4. Settings Sync status and configuration
  5. Extension enablement storage mechanism
"""

import os
import sys
import json
import glob
import subprocess

sys.stdout.reconfigure(encoding='utf-8')

USER_PROFILE = os.environ.get('USERPROFILE', r'C:\Users\hp')
APPDATA = os.environ.get('APPDATA', os.path.join(USER_PROFILE, r'AppData\Roaming'))
LOCALAPPDATA = os.environ.get('LOCALAPPDATA', os.path.join(USER_PROFILE, r'AppData\Local'))

def inspect_argv_json():
    print("--- 1. argv.json Inspection ---")
    argv_paths = [
        os.path.join(USER_PROFILE, r'.vscode\argv.json'),
        os.path.join(APPDATA, r'Code\User\argv.json'),
        r'E:\Migrated_C_Drive\.vscode\argv.json'
    ]
    for p in argv_paths:
        if os.path.exists(p):
            print(f"Found argv.json at: {p}")
            try:
                with open(p, 'r', encoding='utf-8') as f:
                    content = f.read()
                    print(f"Content length: {len(content)} bytes")
                    # Remove line comments for parsing preview if needed
                    lines = [l for l in content.splitlines() if not l.strip().startswith('//')]
                    print(f"Raw text:\n{content}")
            except Exception as e:
                print(f"Error reading {p}: {e}")

def inspect_profiles():
    print("\n--- 2. Profiles Inspection ---")
    user_dir = os.path.join(APPDATA, r'Code\User')
    profiles_dir = os.path.join(user_dir, 'profiles')
    
    # Check default profile settings
    default_settings = os.path.join(user_dir, 'settings.json')
    if os.path.exists(default_settings):
        print(f"Default settings.json exists ({os.path.getsize(default_settings)} bytes)")
        try:
            with open(default_settings, 'r', encoding='utf-8') as f:
                data = json.load(f)
                # Check for profile-related or extension-related settings
                ext_keys = [k for k in data.keys() if 'extension' in k.lower() or 'profile' in k.lower()]
                print(f"  Extension/Profile related settings keys: {ext_keys}")
        except Exception as e:
            print(f"  Error reading default settings.json: {e}")

    # Check profiles directory
    if os.path.exists(profiles_dir):
        profiles = os.listdir(profiles_dir)
        print(f"Profiles directory exists. Found {len(profiles)} profiles: {profiles}")
        for p in profiles:
            p_path = os.path.join(profiles_dir, p)
            if os.path.isdir(p_path):
                contents = os.listdir(p_path)
                print(f"  Profile '{p}': {contents}")
                # Check for extensions.json or settings.json
                p_ext = os.path.join(p_path, 'extensions.json')
                if os.path.exists(p_ext):
                    try:
                        with open(p_ext, 'r', encoding='utf-8') as f:
                            p_ext_data = json.load(f)
                            print(f"    extensions.json in '{p}': {p_ext_data}")
                    except Exception as e:
                        print(f"    error reading extensions.json in '{p}': {e}")
    else:
        print("Profiles directory does not exist.")

    # Check globalStorage/state.vscdb or storage.json
    storage_json = os.path.join(user_dir, 'storage.json')
    if os.path.exists(storage_json):
        print(f"storage.json exists ({os.path.getsize(storage_json)} bytes)")
        try:
            with open(storage_json, 'r', encoding='utf-8') as f:
                st_data = json.load(f)
                print(f"  userDataProfiles in storage.json: {st_data.get('userDataProfiles')}")
                print(f"  activeProfile: {st_data.get('profile')}")
        except Exception as e:
            print(f"  Error reading storage.json: {e}")

def inspect_shortcuts():
    print("\n--- 3. Shortcuts Inspection ---")
    shortcut_locations = [
        os.path.join(USER_PROFILE, 'Desktop'),
        r'C:\Users\Public\Desktop',
        os.path.join(APPDATA, r'Microsoft\Windows\Start Menu\Programs'),
        os.path.join(APPDATA, r'Microsoft\Windows\Start Menu\Programs\Visual Studio Code'),
        r'C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Visual Studio Code',
        os.path.join(APPDATA, r'Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar'),
        os.path.join(APPDATA, r'Microsoft\Internet Explorer\Quick Launch')
    ]
    found_shortcuts = []
    for loc in shortcut_locations:
        if os.path.exists(loc):
            for root, dirs, files in os.walk(loc):
                for f in files:
                    if 'code' in f.lower() and f.endswith('.lnk'):
                        fp = os.path.join(root, f)
                        found_shortcuts.append(fp)
                        print(f"Found shortcut: {fp}")

    if not found_shortcuts:
        print("No .lnk shortcuts with 'code' found in standard locations.")
    return found_shortcuts

def inspect_vscode_cli_capabilities():
    print("\n--- 4. VS Code CLI Capabilities Inspection ---")
    code_cmd = r'C:\Users\hp\AppData\Local\Programs\Microsoft VS Code\bin\code.cmd'
    if os.path.exists(code_cmd):
        res = subprocess.run([code_cmd, '--help'], capture_output=True, text=True)
        print("CLI Help options containing 'profile' or 'extension':")
        for line in res.stdout.splitlines():
            if any(k in line.lower() for k in ['profile', 'extension', 'disable']):
                print(" ", line)

def inspect_settings_sync():
    print("\n--- 5. Settings Sync Inspection ---")
    user_dir = os.path.join(APPDATA, r'Code\User')
    sync_dir = os.path.join(user_dir, 'sync')
    print(f"Sync dir exists: {os.path.exists(sync_dir)}")
    if os.path.exists(sync_dir):
        print(f"Sync dir contents: {os.listdir(sync_dir)}")

def main():
    print("=" * 80)
    print("FORENSIC INSPECTION: VS CODE PERSISTENT CONFIGURATION MECHANISMS")
    print("=" * 80)
    inspect_argv_json()
    inspect_profiles()
    inspect_shortcuts()
    inspect_vscode_cli_capabilities()
    inspect_settings_sync()

if __name__ == '__main__':
    main()
