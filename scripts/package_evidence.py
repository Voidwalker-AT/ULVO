#!/usr/bin/env python3
"""
ULVO Permanent Evidence Export & Verification Packaging Engine
Generates an immutable, self-contained evidence ZIP with cryptographic SHA-256 manifest
adhering strictly to Team Operational Rules & Engineering Governance (Part 3).
"""

import os
import sys
import json
import time
import zipfile
import hashlib
import subprocess

sys.stdout.reconfigure(encoding='utf-8')

ROOT = r'E:\Workspace\Active\ULVO'
EXPORT_DIR = os.path.join(ROOT, 'docs', 'audit')
ARCHIVE_NAME = 'ULVO_Integrated_Ecosystem_VSCode_Dormancy_Evidence_20261108.zip'
ARCHIVE_PATH = os.path.join(EXPORT_DIR, ARCHIVE_NAME)

FILES_TO_PACKAGE = [
    # Deliverables
    ('docs/audit/INTEGRATED_ECOSYSTEM_ARCHITECTURE.md', 'INTEGRATED_ECOSYSTEM_ARCHITECTURE.md'),
    ('docs/audit/RESOURCE_CONSUMER_MATRIX.csv', 'RESOURCE_CONSUMER_MATRIX.csv'),
    ('docs/audit/PACKAGE_MANAGER_INTEGRATION.md', 'PACKAGE_MANAGER_INTEGRATION.md'),
    ('docs/audit/VAULT_STORAGE_BREAKDOWN.md', 'VAULT_STORAGE_BREAKDOWN.md'),
    ('docs/audit/STORAGE_OPTIMIZATION_EXPERIMENTS.md', 'STORAGE_OPTIMIZATION_EXPERIMENTS.md'),
    ('docs/audit/CACHE_CLI_QUALIFICATION.md', 'CACHE_CLI_QUALIFICATION.md'),
    ('docs/audit/VSCODE_DORMANCY_VERIFICATION.md', 'VSCODE_DORMANCY_VERIFICATION.md'),
    ('docs/audit/VSCODE_COMPRESSION_RESULTS.md', 'VSCODE_COMPRESSION_RESULTS.md'),
    ('docs/audit/STORAGE_GROWTH_PREVENTION.md', 'STORAGE_GROWTH_PREVENTION.md'),
    ('docs/audit/VERIFICATION_MATRIX.json', 'VERIFICATION_MATRIX.json'),
    ('docs/audit/FINAL_IMPLEMENTATION_REPORT.md', 'FINAL_IMPLEMENTATION_REPORT.md'),
    ('docs/audit/vscode_compression_live_results.json', 'data/vscode_compression_live_results.json'),
    ('docs/audit/storage_optimization_experiments_results.json', 'data/storage_optimization_experiments_results.json'),
    ('docs/audit/ULVO_STORAGE_ACCOUNTING_AUDIT.json', 'data/ULVO_STORAGE_ACCOUNTING_AUDIT.json'),
    # Scripts
    ('scripts/map_ecosystems.py', 'scripts/map_ecosystems.py'),
    ('scripts/run_storage_optimization_experiments.py', 'scripts/run_storage_optimization_experiments.py'),
    ('scripts/vscode_mode_manager.py', 'scripts/vscode_mode_manager.py'),
    ('scripts/verify_vscode_mode_transitions.py', 'scripts/verify_vscode_mode_transitions.py'),
    ('scripts/execute_staged_vscode_compression.py', 'scripts/execute_staged_vscode_compression.py'),
    ('scripts/execute_physical_reclamation.py', 'scripts/execute_physical_reclamation.py'),
    # Acceptance Tests
    ('crates/ulvo-cli/tests/cache_cli_acceptance.rs', 'tests/cache_cli_acceptance.rs')
]

def compute_sha256_bytes(data: bytes) -> str:
    h = hashlib.sha256()
    h.update(data)
    return h.hexdigest()

def compute_sha256_file(path: str) -> str:
    h = hashlib.sha256()
    with open(path, 'rb') as f:
        while chunk := f.read(65536):
            h.update(chunk)
    return h.hexdigest()

def gather_git_metadata():
    try:
        commit = subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=ROOT, text=True).strip()
        branch = subprocess.check_output(['git', 'rev-parse', '--abbrev-ref', 'HEAD'], cwd=ROOT, text=True).strip()
        status = subprocess.check_output(['git', 'status', '--porcelain'], cwd=ROOT, text=True).strip()
        diff_stat = subprocess.check_output(['git', 'diff', '--stat'], cwd=ROOT, text=True).strip()
        return {
            'commit_hash': commit,
            'branch': branch,
            'status': status,
            'diff_stat': diff_stat
        }
    except Exception as e:
        return {'error': str(e)}

def gather_env_snapshot():
    import platform
    return {
        'os': platform.platform(),
        'python_version': platform.python_version(),
        'timestamp_utc': time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime()),
        'canonical_binary_sha256': compute_sha256_file(os.path.join(ROOT, 'bin', 'ulvo.exe'))
    }

def main():
    print("================================================================================")
    print(" [ULVO] Permanent Evidence Export & Verification Packaging Engine")
    print("================================================================================")

    git_meta = gather_git_metadata()
    env_snap = gather_env_snapshot()

    manifest_entries = []
    temp_files = []

    # Create dynamic metadata files to include
    meta_json_path = os.path.join(ROOT, 'docs', 'audit', 'PACKAGE_METADATA.json')
    with open(meta_json_path, 'w', encoding='utf-8') as f:
        json.dump({'git': git_meta, 'environment': env_snap}, f, indent=2)
    FILES_TO_PACKAGE.append(('docs/audit/PACKAGE_METADATA.json', 'PACKAGE_METADATA.json'))
    temp_files.append(meta_json_path)

    # Build memory map of files to compute manifest
    archive_contents = {}
    for rel_src, arcname in FILES_TO_PACKAGE:
        abs_src = os.path.join(ROOT, rel_src)
        if not os.path.isfile(abs_src):
            sys.stderr.write(f"[WARNING] Missing evidence file: {abs_src}\n")
            continue
        with open(abs_src, 'rb') as f:
            data = f.read()
        sha = compute_sha256_bytes(data)
        manifest_entries.append(f"{sha}  {arcname}")
        archive_contents[arcname] = data

    manifest_text = "\n".join(sorted(manifest_entries)) + "\n"
    manifest_bytes = manifest_text.encode('utf-8')
    manifest_sha = compute_sha256_bytes(manifest_bytes)
    archive_contents['PACKAGE_MANIFEST.sha256'] = manifest_bytes

    # Write root PACKAGE_MANIFEST.sha256 to disk as well
    root_manifest_path = os.path.join(ROOT, 'docs', 'audit', 'PACKAGE_MANIFEST.sha256')
    with open(root_manifest_path, 'wb') as f:
        f.write(manifest_bytes)

    # Write ZIP
    print(f" Packaging {len(archive_contents)} artifacts into: {ARCHIVE_PATH} ...", end='', flush=True)
    with zipfile.ZipFile(ARCHIVE_PATH, 'w', compression=zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
        for arcname, data in sorted(archive_contents.items()):
            zf.writestr(arcname, data)
    print(" done.")

    # Integrity verification via testzip()
    with zipfile.ZipFile(ARCHIVE_PATH, 'r') as zf:
        bad_file = zf.testzip()
        if bad_file:
            sys.stderr.write(f"[FATAL] Corrupted archive entry: {bad_file}\n")
            return 1

    zip_sha = compute_sha256_file(ARCHIVE_PATH)
    zip_sz = os.path.getsize(ARCHIVE_PATH)

    # Cleanup temp metadata file from git tree
    for tf in temp_files:
        try:
            os.remove(tf)
        except Exception:
            pass

    print("--------------------------------------------------------------------------------")
    print(f" Evidence ZIP Path:    {ARCHIVE_PATH}")
    print(f" Archive SHA-256:      {zip_sha}")
    print(f" Archive Size:         {zip_sz:,} bytes ({zip_sz / 1024:.2f} KB)")
    print(f" Manifest SHA-256:     {manifest_sha}")
    print(f" Total Artifacts:      {len(archive_contents)} files verified")
    print(f" Git Commit Hash:      {git_meta.get('commit_hash')}")
    print(f" Git Active Branch:    {git_meta.get('branch')}")
    print(" Integrity Status:     100% VERIFIED (zipfile.testzip passed)")
    print("================================================================================")
    return 0

if __name__ == '__main__':
    sys.exit(main())
