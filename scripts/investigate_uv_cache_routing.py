#!/usr/bin/env python3
"""
ULVO Phase 1: Investigation and Forensic Audit of uv Cache Routing
Inspects all discovered uv executables, registry settings, process environments,
and cache directories across the workstation.
"""

import os
import sys
import json
import winreg
import hashlib
import subprocess

sys.stdout.reconfigure(encoding='utf-8')

ROOT = r'E:\Workspace\Active\ULVO'
VAULT_UV_CACHE = r'E:\Workspace\Active\ULVO\vault\packages\python\uv-cache'
SCOOP_UV_CACHE = r'C:\Users\hp\scoop\persist\uv\cache'
DEFAULT_UV_CACHE = os.path.join(os.environ.get('LOCALAPPDATA', ''), 'uv', 'cache')

UV_CANDIDATE_PATHS = [
    r'E:\Workspace\Active\ULVO\vault\bin\uv.exe',
    r'C:\Users\hp\.local\bin\uv.exe',
    r'C:\Users\hp\scoop\shims\uv.exe',
    r'C:\Users\hp\scoop\apps\uv\0.12.10\uv.exe',
    r'C:\Users\hp\AppData\Local\uv\uv.exe',
]

def compute_sha256(filepath):
    if not os.path.isfile(filepath):
        return None
    h = hashlib.sha256()
    with open(filepath, 'rb') as f:
        while chunk := f.read(65536):
            h.update(chunk)
    return h.hexdigest()

def get_registry_env(key_root, subkey, val_name):
    try:
        with winreg.OpenKey(key_root, subkey, 0, winreg.KEY_READ) as k:
            val, typ = winreg.QueryValueEx(k, val_name)
            return {"value": val, "type": typ}
    except FileNotFoundError:
        return None
    except Exception as e:
        return {"error": str(e)}

def inspect_cache_dir_stats(path):
    if not os.path.isdir(path):
        return {"exists": False, "files": 0, "bytes": 0}
    total_files = 0
    total_bytes = 0
    subdirs = []
    try:
        for entry in os.scandir(path):
            if entry.is_dir():
                subdirs.append(entry.name)
        for root, dirs, files in os.walk(path):
            for fn in files:
                fp = os.path.join(root, fn)
                try:
                    total_bytes += os.path.getsize(fp)
                    total_files += 1
                except Exception:
                    pass
    except Exception as e:
        return {"exists": True, "error": str(e)}
    return {
        "exists": True,
        "files": total_files,
        "bytes": total_bytes,
        "gib": total_bytes / (1024 ** 3),
        "top_subdirectories": sorted(subdirs)
    }

def main():
    print("================================================================================")
    print(" [ULVO Phase 1] uv Executable & Cache Routing Forensic Audit")
    print("================================================================================")

    # 1. Registry Inspection
    hkcu_uv = get_registry_env(winreg.HKEY_CURRENT_USER, r'Environment', 'UV_CACHE_DIR')
    hklm_uv = get_registry_env(winreg.HKEY_LOCAL_MACHINE, r'SYSTEM\CurrentControlSet\Control\Session Manager\Environment', 'UV_CACHE_DIR')
    process_uv = os.environ.get('UV_CACHE_DIR')

    print(f" Registry HKCU\\Environment\\UV_CACHE_DIR:        {hkcu_uv}")
    print(f" Registry HKLM System UV_CACHE_DIR:               {hklm_uv}")
    print(f" Current Process env['UV_CACHE_DIR']:             {process_uv}")
    print("--------------------------------------------------------------------------------")

    # 2. Executable Inspection
    executables_data = {}
    for p in UV_CANDIDATE_PATHS:
        exists = os.path.isfile(p)
        if not exists:
            executables_data[p] = {"exists": False}
            continue

        sha = compute_sha256(p)
        ver_res = subprocess.run([p, '--version'], capture_output=True, text=True)
        version = ver_res.stdout.strip()

        # Probe effective cache dir in default environment
        dir_res = subprocess.run([p, 'cache', 'dir'], capture_output=True, text=True)
        effective_cache = dir_res.stdout.strip()

        # Probe effective cache dir with clean environment (removing process UV_CACHE_DIR)
        clean_env = os.environ.copy()
        clean_env.pop('UV_CACHE_DIR', None)
        dir_clean = subprocess.run([p, 'cache', 'dir'], capture_output=True, text=True, env=clean_env)
        effective_cache_clean = dir_clean.stdout.strip()

        # Probe effective cache dir with explicit override
        override_env = os.environ.copy()
        override_env['UV_CACHE_DIR'] = VAULT_UV_CACHE
        dir_override = subprocess.run([p, 'cache', 'dir'], capture_output=True, text=True, env=override_env)
        effective_cache_override = dir_override.stdout.strip()

        # Probe effective cache dir with CLI flag override
        dir_cli_override = subprocess.run([p, 'cache', 'dir', '--cache-dir', VAULT_UV_CACHE], capture_output=True, text=True)
        effective_cache_cli_override = dir_cli_override.stdout.strip()

        ownership = "Unknown"
        if p.startswith(ROOT):
            ownership = "ULVO Managed Vault"
        elif "scoop" in p.lower():
            ownership = "Scoop Package Manager"
        elif ".local" in p.lower():
            ownership = "User-Local (Astral Installer)"

        executables_data[p] = {
            "exists": True,
            "version": version,
            "sha256": sha,
            "ownership": ownership,
            "effective_cache_in_current_process": effective_cache,
            "effective_cache_without_env_var": effective_cache_clean,
            "effective_cache_with_explicit_env": effective_cache_override,
            "effective_cache_with_cli_flag": effective_cache_cli_override,
        }

        print(f" Executable: {p}")
        print(f"   * Ownership:          {ownership}")
        print(f"   * Version:            {version}")
        print(f"   * SHA-256:            {sha}")
        print(f"   * Current Cache Dir:  {effective_cache}")
        print(f"   * Clean Cache Dir:    {effective_cache_clean}")
        print(f"   * With Vault Env:     {effective_cache_override}")
        print(f"   * With CLI --cache:   {effective_cache_cli_override}")
        print()

    # 3. Cache Directories Inspection
    caches_data = {
        "authoritative_vault": {
            "path": VAULT_UV_CACHE,
            "role": "Authoritative ULVO Vault Cache",
            "stats": inspect_cache_dir_stats(VAULT_UV_CACHE)
        },
        "scoop_persist": {
            "path": SCOOP_UV_CACHE,
            "role": "External Scoop Persist Store",
            "stats": inspect_cache_dir_stats(SCOOP_UV_CACHE)
        },
        "default_localappdata": {
            "path": DEFAULT_UV_CACHE,
            "role": "Default User LocalAppData Store",
            "stats": inspect_cache_dir_stats(DEFAULT_UV_CACHE)
        }
    }

    print("--------------------------------------------------------------------------------")
    print(" Cache Stores Inspection:")
    for key, cdata in caches_data.items():
        st = cdata["stats"]
        print(f" [{key.upper()}] {cdata['path']}")
        print(f"   * Role:     {cdata['role']}")
        print(f"   * Exists:   {st['exists']}")
        if st.get('exists'):
            print(f"   * Files:    {st['files']:,}")
            print(f"   * Size:     {st['bytes'] / (1024**3):.3f} GiB ({st['bytes']:,} bytes)")
            print(f"   * Subdirs:  {st.get('top_subdirectories')}")
        print()

    report = {
        "timestamp": subprocess.check_output(['powershell.exe', '-NoProfile', '-Command', 'Get-Date -Format o'], text=True).strip(),
        "environment": {
            "hkcu_registry_uv_cache_dir": hkcu_uv,
            "hklm_registry_uv_cache_dir": hklm_uv,
            "process_uv_cache_dir": process_uv
        },
        "executables": executables_data,
        "caches": caches_data
    }

    out_file = os.path.join(ROOT, 'docs', 'audit', 'uv_cache_routing_investigation.json')
    with open(out_file, 'w', encoding='utf-8') as f:
        json.dump(report, f, indent=2)
    print(f" Saved full investigation report to: {out_file}")
    return 0

if __name__ == '__main__':
    sys.exit(main())
