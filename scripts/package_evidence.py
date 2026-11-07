#!/usr/bin/env python3
"""
ULVO Private Evidence Packaging Engine
Packages audit reports, verification matrices, and scripts into a verifiable evidence ZIP
and generates cryptographic SHA-256 manifests.
"""

import os
import sys
import zipfile
import hashlib
import time

sys.stdout.reconfigure(encoding='utf-8')

def compute_sha256(path):
    h = hashlib.sha256()
    with open(path, 'rb') as f:
        while chunk := f.read(65536):
            h.update(chunk)
    return h.hexdigest()

def main():
    base_dir = r'E:\Workspace\Active\ULVO'
    out_dir = os.path.join(base_dir, 'docs', 'audit')
    zip_name = 'ULVO_Persistent_VSCode_Mode_Storage_Reduction_Evidence_20261108.zip'
    zip_path = os.path.join(out_dir, zip_name)
    manifest_name = 'PACKAGE_MANIFEST_PERSISTENT_VSCODE_STORAGE.sha256'
    manifest_path = os.path.join(out_dir, manifest_name)

    files_to_package = [
        # Documentation & Reports
        r'docs\audit\FINAL_REPORT.md',
        r'docs\audit\VERIFICATION_MATRIX.json',
        r'docs\audit\VSCODE_PERSISTENT_MODE_IMPLEMENTATION.md',
        r'docs\audit\VSCODE_MODE_VERIFICATION.md',
        r'docs\audit\ULVO_STORAGE_ACCOUNTING_CORRECTION.md',
        r'docs\audit\ULVO_STORAGE_ACCOUNTING_AUDIT.json',
        r'docs\audit\PHYSICAL_RECLAMATION_PLAN.md',
        r'docs\audit\RECLAMATION_EXECUTION_REPORT.md',
        r'docs\audit\VSCODE_COMPRESSION_EXPERIMENT.md',
        r'docs\audit\vscode_compression_experiment_results.json',
        r'docs\audit\COMPRESSION_VERIFICATION.md',
        r'docs\audit\STORAGE_GROWTH_PREVENTION.md',

        # Scripts & Launchers
        r'bin\vscode-lite.cmd',
        r'bin\vscode-lite.ps1',
        r'bin\vscode-full.cmd',
        r'bin\vscode-full.ps1',
        r'bin\vscode-status.cmd',
        r'bin\vscode-status.ps1',
        r'scripts\vscode_mode_manager.py',
        r'scripts\correct_ulvo_storage_accounting.py',
        r'scripts\test_storage_accounting_synthetic.py',
        r'scripts\execute_physical_reclamation.py',
        r'scripts\test_vscode_extension_compression.py',
        r'scripts\verify_vscode_mode_transitions.py',
        r'tests\test_hardening.py'
    ]

    print("================================================================================")
    print(" [ULVO] Packaging Evidence Archive & Generating Cryptographic Manifest")
    print("================================================================================")

    manifest_lines = []
    with zipfile.ZipFile(zip_path, 'w', compression=zipfile.ZIP_DEFLATED) as zf:
        for rel_path in files_to_package:
            full_path = os.path.join(base_dir, rel_path)
            if os.path.isfile(full_path):
                file_hash = compute_sha256(full_path)
                arcname = rel_path.replace('\\', '/')
                zf.write(full_path, arcname=arcname)
                manifest_lines.append(f"{file_hash}  {arcname}")
                print(f" Packed: {arcname:<60} (SHA256: {file_hash[:16]}...)")
            else:
                print(f" [WARN] File missing: {rel_path}")

    # Integrity verification of ZIP
    with zipfile.ZipFile(zip_path, 'r') as zf:
        bad_file = zf.testzip()
        if bad_file:
            print(f" [ERROR] Corrupted file in archive: {bad_file}")
            return 1
        print(" [VERIFIED] Archive CRC/Decompression verification passed (testzip OK).")

    # Write manifest
    with open(manifest_path, 'w', encoding='utf-8') as f:
        f.write("# ULVO Cryptographic Manifest — Persistent VS Code Mode & Storage Reduction\n")
        f.write(f"# Timestamp: {time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime())}\n")
        f.write(f"# Repository: {base_dir}\n")
        f.write("\n".join(manifest_lines) + "\n")

    print(f" Manifest exported: {manifest_path}")

    zip_hash = compute_sha256(zip_path)
    zip_size = os.path.getsize(zip_path)
    print("--------------------------------------------------------------------------------")
    print(f" Archive Absolute Path: {zip_path}")
    print(f" Archive Size:          {zip_size:,} bytes ({zip_size / 1024:.2f} KB)")
    print(f" Archive SHA-256:       {zip_hash}")
    print("================================================================================")
    return 0

if __name__ == '__main__':
    sys.exit(main())
