import os, sys, json, csv, ctypes, subprocess
from ctypes import wintypes
from pathlib import Path

_GetCompressedFileSizeW = ctypes.windll.kernel32.GetCompressedFileSizeW
_GetCompressedFileSizeW.argtypes = [wintypes.LPCWSTR, ctypes.POINTER(wintypes.DWORD)]
_GetCompressedFileSizeW.restype = wintypes.DWORD

FILE_ATTRIBUTE_REPARSE_POINT = 0x0400

def get_file_allocated_size(path):
    high = wintypes.DWORD(0)
    low = _GetCompressedFileSizeW(path, ctypes.byref(high))
    if low == 0xFFFFFFFF and ctypes.GetLastError() != 0:
        try:
            return os.path.getsize(path)
        except:
            return 0
    return (high.value << 32) + low

def is_reparse_point(path):
    try:
        attrs = ctypes.windll.kernel32.GetFileAttributesW(path)
        if attrs == 0xFFFFFFFF:
            return False
        return bool(attrs & FILE_ATTRIBUTE_REPARSE_POINT)
    except:
        return False

def measure_path(p):
    if not os.path.exists(p):
        return None
    if not os.path.isdir(p):
        try:
            l = os.path.getsize(p)
            a = get_file_allocated_size(p)
            rp = 1 if is_reparse_point(p) else 0
            return {
                "exists": True, "is_file": True,
                "logical_bytes": l, "allocated_bytes": a,
                "file_count": 1, "dir_count": 0, "reparse_count": rp
            }
        except Exception as e:
            return None

    logical_bytes = 0
    allocated_bytes = 0
    file_count = 0
    dir_count = 0
    reparse_count = 0
    visited_dirs = set()

    for root, dirs, files in os.walk(p, topdown=True):
        real_root = os.path.realpath(root)
        if real_root in visited_dirs:
            dirs[:] = []
            continue
        visited_dirs.add(real_root)

        non_reparse_dirs = []
        for d in dirs:
            d_path = os.path.join(root, d)
            if is_reparse_point(d_path):
                reparse_count += 1
            else:
                non_reparse_dirs.append(d)
                dir_count += 1
        dirs[:] = non_reparse_dirs

        for f in files:
            f_path = os.path.join(root, f)
            if is_reparse_point(f_path):
                reparse_count += 1
                continue
            try:
                st = os.stat(f_path, follow_symlinks=False)
                logical_bytes += st.st_size
                allocated_bytes += get_file_allocated_size(f_path)
                file_count += 1
            except Exception:
                pass

    return {
        "exists": True, "is_file": False,
        "logical_bytes": logical_bytes, "allocated_bytes": allocated_bytes,
        "file_count": file_count, "dir_count": dir_count, "reparse_count": reparse_count
    }

targets = [
    # Python runtimes
    {"id": "PY-1", "category": "Python Runtime", "path": r"C:\Program Files\Python310", "version": "3.10.11", "owner": "WinGet / InnoSetup", "ulvo_equiv": "vault/runtimes/python/cpython-3.11.16", "classification": "DUPLICATE_CANDIDATE"},
    {"id": "PY-2", "category": "Python Runtime", "path": r"C:\Users\hp\AppData\Local\Programs\Python\Python311", "version": "3.11.9", "owner": "WinGet / User Installer", "ulvo_equiv": "vault/runtimes/python/cpython-3.11.16", "classification": "DUPLICATE_CANDIDATE"},
    {"id": "PY-3", "category": "Python Runtime", "path": r"C:\Users\hp\AppData\Local\Programs\Python\Python313", "version": "3.13.0", "owner": "WinGet / User Installer", "ulvo_equiv": "None", "classification": "EXTERNALLY_REQUIRED"},
    {"id": "PY-4", "category": "Python Runtime", "path": r"C:\Users\hp\scoop\persist\uv\python\versions\cpython-3.11.16-windows-x86_64-none", "version": "3.11.16", "owner": "Scoop (uv)", "ulvo_equiv": "vault/runtimes/python/cpython-3.11.16", "classification": "ALREADY_MANAGED"},
    
    # uv / pip caches & tools
    {"id": "UV-1", "category": "uv Cache", "path": r"C:\Users\hp\scoop\persist\uv\cache", "version": "uv 0.12.10 cache", "owner": "Scoop (uv)", "ulvo_equiv": "vault/packages/python/uv-cache", "classification": "ALREADY_MANAGED"},
    {"id": "UV-2", "category": "uv Toolchain", "path": r"C:\Users\hp\.local\bin\uv.exe", "version": "uv 0.6.14", "owner": "Standalone Installer", "ulvo_equiv": "vault/bin/uv.exe", "classification": "DUPLICATE_CANDIDATE"},
    {"id": "PIP-1", "category": "pip Cache", "path": r"C:\Users\hp\AppData\Local\pip", "version": "pip cache", "owner": "pip / Python", "ulvo_equiv": "vault/packages/python/uv-cache", "classification": "MIGRATABLE"},
    
    # Cargo / Rust
    {"id": "RUST-1", "category": "Rust Toolchain/Cache", "path": r"C:\Users\hp\.cargo", "version": "cargo / crates.io", "owner": "rustup / cargo", "ulvo_equiv": "vault/runtimes/rust/cargo", "classification": "ALREADY_MANAGED"},
    {"id": "RUST-2", "category": "Rust Toolchains", "path": r"C:\Users\hp\.rustup", "version": "rustup toolchains", "owner": "rustup", "ulvo_equiv": "vault/runtimes/rust/rustup", "classification": "ALREADY_MANAGED"},

    # Node / npm / pnpm
    {"id": "NODE-1", "category": "Node Runtime", "path": r"C:\Program Files\nodejs", "version": "23.11.0", "owner": "WinGet / MSI", "ulvo_equiv": "None", "classification": "EXTERNALLY_REQUIRED"},
    {"id": "NPM-1", "category": "npm Cache", "path": r"C:\Users\hp\AppData\Local\npm-cache", "version": "npm cache", "owner": "npm", "ulvo_equiv": "None", "classification": "MIGRATABLE"},
    {"id": "NPM-2", "category": "npm Logs/Staging", "path": r"C:\Users\hp\.npm", "version": "npm state", "owner": "npm", "ulvo_equiv": "None", "classification": "MIGRATABLE"},
    {"id": "NPM-3", "category": "npm Global Packages", "path": r"C:\Users\hp\AppData\Roaming\npm", "version": "npm global", "owner": "npm", "ulvo_equiv": "None", "classification": "EXTERNALLY_REQUIRED"},
    {"id": "PNPM-1", "category": "pnpm Cache/Store", "path": r"C:\Users\hp\AppData\Local\pnpm", "version": "pnpm cache", "owner": "pnpm", "ulvo_equiv": "None", "classification": "MIGRATABLE"},

    # MSYS2 / MinGW
    {"id": "MSYS-1", "category": "MSYS2 Toolchain", "path": r"C:\msys64", "version": "20240727", "owner": "Manual / InnoSetup", "ulvo_equiv": "vault/toolchains/msys2", "classification": "ALREADY_MANAGED"},

    # Go / Java
    {"id": "GO-1", "category": "Go Runtime", "path": r"C:\Program Files\Go", "version": "1.26.5", "owner": "WinGet / MSI", "ulvo_equiv": "None", "classification": "EXTERNALLY_REQUIRED"},
    {"id": "GO-2", "category": "Go Cache", "path": r"C:\Users\hp\go", "version": "GOPATH / mod cache", "owner": "go tool", "ulvo_equiv": "None", "classification": "MIGRATABLE"},
    {"id": "JAVA-1", "category": "Java JRE", "path": r"C:\Program Files\Java\jre1.8.0_451", "version": "8u451", "owner": "Oracle / WinGet", "ulvo_equiv": "None", "classification": "DUPLICATE_CANDIDATE"},
    {"id": "JAVA-2", "category": "Java Symlink", "path": r"C:\Program Files\Java\latest", "version": "8u451 symlink", "owner": "Oracle / Manual", "ulvo_equiv": "None", "classification": "DUPLICATE_CANDIDATE"},
    {"id": "JAVA-3", "category": "Java JDK", "path": r"C:\Program Files\Eclipse Adoptium\jdk-17.0.16.8-hotspot", "version": "17.0.16.8", "owner": "WinGet / Adoptium", "ulvo_equiv": "None", "classification": "DUPLICATE_CANDIDATE"},
    {"id": "JAVA-4", "category": "Java JDK", "path": r"C:\Program Files\Eclipse Adoptium\jdk-21.0.4.7-hotspot", "version": "21.0.4.7", "owner": "WinGet / Adoptium", "ulvo_equiv": "None", "classification": "EXTERNALLY_REQUIRED"},
    {"id": "JAVA-5", "category": "Java JDK", "path": r"C:\Program Files\RedHat\java-21-openjdk-21.0.4.0.7-1", "version": "21.0.4.0.7-1", "owner": "WinGet / RedHat MSI", "ulvo_equiv": "None", "classification": "DUPLICATE_CANDIDATE"},
    {"id": "JAVA-6", "category": "Java JRE", "path": r"C:\Program Files\RedHat\java-21-openjdk-21.0.4.0.7-1.jre", "version": "21.0.4.0.7-1 JRE", "owner": "WinGet / RedHat MSI", "ulvo_equiv": "None", "classification": "DUPLICATE_CANDIDATE"},
    {"id": "GRADLE-1", "category": "Gradle Cache", "path": r"C:\Users\hp\.gradle", "version": "Gradle cache", "owner": "gradle", "ulvo_equiv": "None", "classification": "MIGRATABLE"},
    {"id": "M2-1", "category": "Maven Cache", "path": r"C:\Users\hp\.m2", "version": "Maven m2 cache", "owner": "maven", "ulvo_equiv": "None", "classification": "MIGRATABLE"},

    # AI / ML Caches
    {"id": "HF-1", "category": "HuggingFace Cache (C:)", "path": r"C:\Users\hp\.cache\huggingface", "version": "HF Hub cache", "owner": "huggingface_hub", "ulvo_equiv": "None", "classification": "DUPLICATE_CANDIDATE"},
    {"id": "HF-2", "category": "HuggingFace Cache (E:)", "path": r"E:\cache\huggingface", "version": "HF Hub cache", "owner": "huggingface_hub", "ulvo_equiv": "None", "classification": "MIGRATABLE"},
    {"id": "TORCH-1", "category": "PyTorch Cache (E:)", "path": r"E:\cache\torch", "version": "Torch hub / kernels", "owner": "torch", "ulvo_equiv": "None", "classification": "MIGRATABLE"},
    {"id": "TORCH-2", "category": "PyTorch Inductor Temp (E:)", "path": r"E:\cache\temp\torchinductor_hp", "version": "TorchInductor", "owner": "torch", "ulvo_equiv": "None", "classification": "MIGRATABLE"},

    # Docker / WSL Virtual Disks & Tools
    {"id": "DOCKER-1", "category": "Docker Data VHDX", "path": r"E:\Docker\DockerDesktopWSL\disk\docker_data.vhdx", "version": "Docker 29.7.2 data", "owner": "Docker Desktop", "ulvo_equiv": "None", "classification": "EXTERNALLY_REQUIRED"},
    {"id": "DOCKER-2", "category": "Docker Main VHDX", "path": r"E:\Docker\DockerDesktopWSL\main\ext4.vhdx", "version": "Docker Desktop distro", "owner": "Docker Desktop", "ulvo_equiv": "None", "classification": "EXTERNALLY_REQUIRED"},
    {"id": "DOCKER-3", "category": "Docker Desktop Binaries", "path": r"C:\Program Files\Docker\Docker", "version": "4.88.0", "owner": "WinGet / Docker Inc", "ulvo_equiv": "None", "classification": "EXTERNALLY_REQUIRED"},
    {"id": "DOCKER-4", "category": "Docker AppData", "path": r"C:\Users\hp\AppData\Local\Docker", "version": "Docker AppData", "owner": "Docker Desktop", "ulvo_equiv": "None", "classification": "EXTERNALLY_REQUIRED"},
    {"id": "WSL-1", "category": "WSL2 Ubuntu Root VHDX", "path": r"E:\WSL\ext4.vhdx", "version": "Ubuntu 22.04/24.04 WSL2", "owner": "WSL2", "ulvo_equiv": "None", "classification": "EXTERNALLY_REQUIRED"},

    # Scoop Tool Suite & Cache
    {"id": "SCOOP-1", "category": "Scoop Apps", "path": r"C:\Users\hp\scoop\apps", "version": "cmake, ninja, fd, rg, etc", "owner": "Scoop", "ulvo_equiv": "vault/bin (partial)", "classification": "EXTERNALLY_REQUIRED"},
    {"id": "SCOOP-2", "category": "Scoop Cache", "path": r"C:\Users\hp\scoop\cache", "version": "Scoop download cache", "owner": "Scoop", "ulvo_equiv": "None", "classification": "MIGRATABLE"},

    # ULVO Vault internal reference baselines (for exact comparison)
    {"id": "ULVO-PY", "category": "ULVO Vault Python", "path": r"E:\Workspace\Active\ULVO\vault\runtimes\python\cpython-3.11.16-windows-x86_64-none", "version": "cpython-3.11.16", "owner": "ULVO", "ulvo_equiv": "SELF", "classification": "PROTECTED"},
    {"id": "ULVO-RUST-CARGO", "category": "ULVO Vault Rust Cargo", "path": r"E:\Workspace\Active\ULVO\vault\runtimes\rust\cargo", "version": "cargo runtime", "owner": "ULVO", "ulvo_equiv": "SELF", "classification": "PROTECTED"},
    {"id": "ULVO-RUST-RUSTUP", "category": "ULVO Vault Rust Rustup", "path": r"E:\Workspace\Active\ULVO\vault\runtimes\rust\rustup", "version": "rustup runtime", "owner": "ULVO", "ulvo_equiv": "SELF", "classification": "PROTECTED"},
    {"id": "ULVO-MSYS2", "category": "ULVO Vault MSYS2", "path": r"E:\Workspace\Active\ULVO\vault\toolchains\msys2", "version": "msys2 ucrt64", "owner": "ULVO", "ulvo_equiv": "SELF", "classification": "PROTECTED"},
    {"id": "ULVO-UVCACHE", "category": "ULVO Vault uv Cache", "path": r"E:\Workspace\Active\ULVO\vault\packages\python\uv-cache", "version": "uv package cache", "owner": "ULVO", "ulvo_equiv": "SELF", "classification": "PROTECTED"},
    {"id": "ULVO-CAS", "category": "ULVO Vault CAS Store", "path": r"E:\Workspace\Active\ULVO\vault\packages\cas", "version": "content-addressed store", "owner": "ULVO", "ulvo_equiv": "SELF", "classification": "PROTECTED"}
]

print(f"Starting measurement of {len(targets)} targets...")
results = []
for t in targets:
    p = t["path"]
    m = measure_path(p)
    if m:
        entry = {**t, **m}
        entry["logical_mb"] = round(m["logical_bytes"] / (1024*1024), 2)
        entry["allocated_mb"] = round(m["allocated_bytes"] / (1024*1024), 2)
        entry["logical_gb"] = round(m["logical_bytes"] / (1024*1024*1024), 3)
        entry["allocated_gb"] = round(m["allocated_bytes"] / (1024*1024*1024), 3)
        results.append(entry)
        print(f"[{entry['id']}] {entry['category']}: {entry['logical_mb']} MB (Alloc: {entry['allocated_mb']} MB) - {p}")
    else:
        print(f"[{t['id']}] MISSING: {p}")

with open(r"C:\Users\hp\.gemini\antigravity\brain\74d5f39b-eb19-4eea-b15f-87d1cbf882ba\scratch\audit_results.json", "w", encoding="utf-8") as f:
    json.dump(results, f, indent=2)

print(f"Successfully measured {len(results)} locations.")
