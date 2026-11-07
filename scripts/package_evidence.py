#!/usr/bin/env python3
"""
ULVO Forensic Evidence Packaging Script (VS Code Dormancy & Storage Reconciliation)
Packages audit deliverables, scripts, and verification metrics into a self-contained ZIP archive,
computes cryptographic SHA-256 digests, and validates archive integrity.
"""

import os
import sys
import zipfile
import hashlib
import time

sys.stdout.reconfigure(encoding='utf-8')

ULVO_ROOT = r'E:\Workspace\Active\ULVO'
AUDIT_DIR = os.path.join(ULVO_ROOT, 'docs', 'audit')
ZIP_OUT = os.path.join(AUDIT_DIR, 'ULVO_VSCode_Dormancy_Storage_Reconciliation_Evidence_20261108.zip')
MANIFEST_OUT = os.path.join(AUDIT_DIR, 'PACKAGE_MANIFEST_DORMANCY_RECONCILIATION.sha256')

def sha256_file(path):
    h = hashlib.sha256()
    with open(path, 'rb') as f:
        while chunk := f.read(65536):
            h.update(chunk)
    return h.hexdigest()

def main():
    print("Packaging Forensic Evidence Archive...")

    # Files to include
    doc_files = [
        'VSCODE_DORMANCY_DESIGN.md',
        'VSCODE_COMPRESSION_EXPERIMENT.md',
        'ULVO_STORAGE_ACCOUNTING_RECONCILIATION.md',
        'CARGO_RETENTION_SAFETY_FIX.md',
        'STORAGE_GROWTH_PREVENTION.md',
        'VERIFICATION_MATRIX.json',
        'FINAL_REPORT.md',
        'vscode_extensions_inventory.json',
        'vscode_compression_experiment_results.json',
        'storage_reconciliation_empirical.json'
    ]

    bin_files = [
        'vscode-lite.cmd',
        'vscode-lite.ps1',
        'vscode-full.cmd',
        'vscode-full.ps1'
    ]

    script_files = [
        'vscode_launcher.py',
        'reclaim_e_drive.py',
        'inspect_vscode_extensions.py',
        'experiment_vscode_compression.py',
        'reconcile_ulvo_storage.py',
        'package_evidence.py'
    ]

    # Remove old zip if present
    if os.path.exists(ZIP_OUT):
        os.remove(ZIP_OUT)

    manifest_entries = []

    with zipfile.ZipFile(ZIP_OUT, 'w', compression=zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
        # Add doc files
        for df in doc_files:
            fp = os.path.join(AUDIT_DIR, df)
            arcname = f"docs/audit/{df}"
            if os.path.exists(fp):
                zf.write(fp, arcname=arcname)
                h = sha256_file(fp)
                manifest_entries.append((h, arcname))
                print(f"  Added {arcname} (SHA-256: {h[:12]}...)")
            else:
                print(f"  WARNING: Missing doc file {fp}")

        # Add bin files
        for bf in bin_files:
            fp = os.path.join(ULVO_ROOT, 'bin', bf)
            arcname = f"bin/{bf}"
            if os.path.exists(fp):
                zf.write(fp, arcname=arcname)
                h = sha256_file(fp)
                manifest_entries.append((h, arcname))
                print(f"  Added {arcname} (SHA-256: {h[:12]}...)")
            else:
                print(f"  WARNING: Missing bin file {fp}")

        # Add script files
        for sf in script_files:
            fp = os.path.join(ULVO_ROOT, 'scripts', sf)
            arcname = f"scripts/{sf}"
            if os.path.exists(fp):
                zf.write(fp, arcname=arcname)
                h = sha256_file(fp)
                manifest_entries.append((h, arcname))
                print(f"  Added {arcname} (SHA-256: {h[:12]}...)")
            else:
                print(f"  WARNING: Missing script file {fp}")

    # Verify zip integrity
    with zipfile.ZipFile(ZIP_OUT, 'r') as zf:
        test_res = zf.testzip()
        assert test_res is None, f"Zip integrity test failed on {test_res}"
        print(f"Zipfile integrity test PASSED cleanly!")

    zip_hash = sha256_file(ZIP_OUT)
    zip_size = os.path.getsize(ZIP_OUT)
    print(f"Final Evidence ZIP: {ZIP_OUT}")
    print(f"Size: {zip_size:,} bytes ({zip_size/(1024*1024):.2f} MB)")
    print(f"SHA-256: {zip_hash}")

    # Write manifest
    with open(MANIFEST_OUT, 'w', encoding='utf-8') as f:
        f.write(f"# ULVO VS Code Dormancy & Storage Reconciliation Evidence Manifest\n")
        f.write(f"# Generated: {time.strftime('%Y-%m-%d %H:%M:%S')}\n")
        f.write(f"# Evidence ZIP: ULVO_VSCode_Dormancy_Storage_Reconciliation_Evidence_20261108.zip\n")
        f.write(f"# Evidence ZIP SHA-256: {zip_hash}\n")
        f.write(f"# Evidence ZIP Size: {zip_size} bytes\n\n")
        for h, name in sorted(manifest_entries, key=lambda x: x[1]):
            f.write(f"{h}  {name}\n")

    print(f"Package manifest generated: {MANIFEST_OUT}")

if __name__ == '__main__':
    main()
