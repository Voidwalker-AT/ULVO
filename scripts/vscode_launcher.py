#!/usr/bin/env python3
"""
VS Code Launcher: vscode-lite and vscode-full
Resolves the actual VS Code installation dynamically, handles already-running instances,
and launches either in lightweight mode (extensions disabled) or full mode (normal extensions).

Preserves:
  - All existing extensions on disk (zero deletions or archive modifications)
  - All extension settings, user settings, and workspace preferences
  - User profiles in %APPDATA%/Code/User
  - Themes and preferences (native themes load cleanly without extensions)
  - Project files and git repositories
  - Extension update metadata (.obsolete, extensions.json)
"""

import os
import sys
import shutil
import subprocess
import argparse

sys.stdout.reconfigure(encoding='utf-8')

def find_vscode_executable():
    """
    Dynamically resolves the actual VS Code executable.
    Checks:
      1. PATH resolution (code.cmd, code.exe, code)
      2. User local AppData (standard user installer)
      3. System Program Files (system installer x64 and x86)
      4. Migrated C drive CLI path
    """
    # 1. PATH search
    for name in ['code.cmd', 'code.exe', 'code']:
        p = shutil.which(name)
        if p and os.path.isfile(p):
            return os.path.abspath(p)

    # 2. Known Windows standard locations
    userprofile = os.environ.get('USERPROFILE', r'C:\Users\hp')
    localappdata = os.environ.get('LOCALAPPDATA', os.path.join(userprofile, r'AppData\Local'))
    programfiles = os.environ.get('ProgramFiles', r'C:\Program Files')
    programfiles_x86 = os.environ.get('ProgramFiles(x86)', r'C:\Program Files (x86)')

    candidates = [
        os.path.join(localappdata, r'Programs\Microsoft VS Code\bin\code.cmd'),
        os.path.join(localappdata, r'Programs\Microsoft VS Code\Code.exe'),
        os.path.join(programfiles, r'Microsoft VS Code\bin\code.cmd'),
        os.path.join(programfiles, r'Microsoft VS Code\Code.exe'),
        os.path.join(programfiles_x86, r'Microsoft VS Code\bin\code.cmd'),
        os.path.join(programfiles_x86, r'Microsoft VS Code\Code.exe'),
        r'E:\Migrated_C_Drive\.vscode\cli\code.exe'
    ]

    for c in candidates:
        if os.path.isfile(c):
            return os.path.abspath(c)

    return None

def check_running_vscode_instances():
    """
    Checks if any Code.exe processes are currently running.
    Returns list of PIDs found.
    """
    try:
        # Use tasklist for fast, native Windows process inspection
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

def launch_vscode(mode, extra_args=None, dry_run=False):
    """
    Launches VS Code in either 'lite' or 'full' mode.
    """
    extra_args = extra_args or []
    code_path = find_vscode_executable()

    if not code_path:
        sys.stderr.write("ERROR: Visual Studio Code executable could not be resolved on this system.\n")
        sys.stderr.write("Checked PATH and standard locations (%LOCALAPPDATA%\\Programs\\Microsoft VS Code, Program Files).\n")
        return 1

    running_pids = check_running_vscode_instances()
    is_running = len(running_pids) > 0

    cmd = [code_path]

    if mode == 'lite':
        # Lightweight mode: Disable all installed extensions
        # VS Code documentation notes:
        #   --disable-extensions: Disable all installed extensions. This option is not persisted
        #                         and is effective only when the command opens a new window.
        # We also pass --new-window (-n) to ensure a separate isolated window is instantiated.
        cmd.extend(['--disable-extensions', '--new-window'])

        if is_running:
            print("[INFO] VS Code is currently running in another window (PIDs: {}).".format(
                ", ".join(str(p) for p in running_pids[:3]) + ("..." if len(running_pids) > 3 else "")
            ))
            print("[INFO] Launching isolated new window with '--disable-extensions -n'.")
            print("[NOTE] Existing active windows will remain unaffected with their extensions active.")
        else:
            print("[INFO] Launching VS Code in Lightweight Mode (all extensions disabled for this session).")
            print("[INFO] Settings, user profiles, and built-in themes remain fully available.")

    elif mode == 'full':
        # Full mode: Standard launch with all installed extensions enabled
        if is_running:
            print("[INFO] VS Code is already running. Opening in active/new window with full extensions.")
        else:
            print("[INFO] Launching VS Code in Full Mode (all extensions enabled).")
    else:
        sys.stderr.write(f"ERROR: Unknown mode '{mode}'. Supported modes are 'lite' and 'full'.\n")
        return 1

    # Append any user-supplied paths or flags
    cmd.extend(extra_args)

    print(f"[EXEC] Command: {' '.join(cmd)}")

    if dry_run:
        print("[DRY-RUN] Process launch skipped.")
        return 0

    try:
        # Launch non-blocking detached process so the terminal returns immediately
        if os.name == 'nt':
            # DETACHED_PROCESS = 0x00000008, CREATE_NEW_PROCESS_GROUP = 0x00000200
            creationflags = 0x00000008 | 0x00000200
            proc = subprocess.Popen(cmd, creationflags=creationflags, close_fds=True)
        else:
            proc = subprocess.Popen(cmd, start_new_session=True)
        print(f"[SUCCESS] VS Code launched successfully (PID: {proc.pid}).")
        return 0
    except Exception as e:
        sys.stderr.write(f"ERROR launching VS Code: {e}\n")
        return 1

def main():
    parser = argparse.ArgumentParser(description="ULVO VS Code Mode Launcher (vscode-lite / vscode-full)")
    parser.add_argument('--mode', choices=['lite', 'full'], required=True,
                        help="Launch mode: 'lite' disables extensions; 'full' enables normal extensions.")
    parser.add_argument('--dry-run', action='store_true',
                        help="Resolve path, verify running instances, and display launch command without executing.")
    parser.add_argument('vscode_args', nargs=argparse.REMAINDER,
                        help="Optional paths, files, or flags to forward to VS Code.")

    args = parser.parse_args()
    return launch_vscode(args.mode, args.vscode_args, args.dry_run)

if __name__ == '__main__':
    sys.exit(main())
