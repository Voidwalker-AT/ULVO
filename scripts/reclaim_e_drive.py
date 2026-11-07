#!/usr/bin/env python3
"""
ULVO E: Drive Forensic Storage Reclamation Engine
Reproducible, multi-stage physical storage recovery on E: volume:
  Stage 1: Dead test fixtures, temporary run artifacts, and obsolete isolated targets in scripts/output & vault/scratch
  Stage 2: Superseded Cargo test binaries, incremental cache, and obsolete build script outputs in target/debug
  Stage 3: Transparent NTFS compression on large historical diagnostic dumps in scripts/output

Strictly preserves:
  - bin/ulvo.exe (canonical CLI binary)
  - CrossModalLab project and environment
  - target/release binaries
  - All source code, docs, active test suites, and final summary reports
  - External user directories (pgames, huggingface, Docker, WSL, ARCHIVE, Migrated_C_Drive)
"""

import os
import sys
import shutil
import glob
import subprocess
import stat
import time

sys.stdout.reconfigure(encoding='utf-8')

ULVO_ROOT = r'E:\Workspace\Active\ULVO'
E_ROOT = r'E:'

def get_e_free_bytes():
    return shutil.disk_usage(E_ROOT).free

def on_rm_error(func, path, exc_info):
    os.chmod(path, stat.S_IWRITE)
    func(path)

def safe_rmtree(path, label=""):
    if not os.path.exists(path):
        return 0, 0
    total_bytes = 0
    file_count = 0
    for root, dirs, files in os.walk(path):
        for f in files:
            fp = os.path.join(root, f)
            try:
                total_bytes += os.path.getsize(fp)
                file_count += 1
            except Exception:
                pass
    try:
        shutil.rmtree(path, onerror=on_rm_error)
        print(f"  [REMOVED DIR]  {label or path} ({file_count} files, {total_bytes/(1024*1024):.2f} MB)")
        return total_bytes, file_count
    except Exception as e:
        print(f"  [ERROR REMOVING] {path}: {e}")
        return 0, 0

def safe_remove_file(path, label=""):
    if not os.path.exists(path):
        return 0
    try:
        sz = os.path.getsize(path)
        os.chmod(path, stat.S_IWRITE)
        os.remove(path)
        print(f"  [REMOVED FILE] {label or path} ({sz/(1024*1024):.2f} MB)")
        return sz
    except Exception as e:
        print(f"  [ERROR REMOVING FILE] {path}: {e}")
        return 0

def run_compact(path):
    if not os.path.exists(path):
        return
    cmd = ['compact', '/c', path]
    try:
        subprocess.run(cmd, capture_output=True, text=True, check=True)
        print(f"  [COMPACTED]    {path}")
    except Exception as e:
        print(f"  [COMPACT ERROR] {path}: {e}")

def main():
    print("=" * 80)
    print("ULVO E: DRIVE FORENSIC RECLAMATION - STAGED EXECUTION")
    print("=" * 80)

    initial_free = get_e_free_bytes()
    print(f"Initial E: Free Space: {initial_free:,} bytes ({initial_free/(1024**3):.3f} GiB / {initial_free/1e9:.3f} GB)")

    # STAGE 1: Purge dead test fixtures, isolated targets, and scratch
    print("\n--- STAGE 1: Purging Dead Test Fixtures & Obsolete Isolated Targets ---")
    stage1_bytes = 0
    stage1_files = 0

    # 1.1 agent-lifecycle-repair-20261105
    al_dir = os.path.join(ULVO_ROOT, 'scripts', 'output', 'agent-lifecycle-repair-20261105')
    if os.path.exists(al_dir):
        for t in [
            'temp', 'frozen-pair-lifecycle', 'pair-fixtures',
            'lifecycle-attempt1', 'lifecycle-attempt2', 'lifecycle-attempt3',
            'lifecycle-attempt4', 'lifecycle-attempt5', 'lifecycle-attempt6',
            'lifecycle-final-unicode-Ω-开发', 'lifecycle-ps7',
            'fresh shell ps51 unicode Ω 开发', 'fresh shell r2 ps51 unicode Ω 开发',
            'fresh shell r2 ps7 unicode Ω 开发', 'fresh shell r3 ps51 unicode Ω 开发',
            'fresh shell r3 ps7 unicode Ω 开发'
        ]:
            b, c = safe_rmtree(os.path.join(al_dir, t), f"agent-lifecycle-repair-20261105/{t}")
            stage1_bytes += b
            stage1_files += c

    # 1.2 native-evidence-20261031 isolated-target
    ne_target = os.path.join(ULVO_ROOT, 'scripts', 'output', 'native-evidence-20261031', 'isolated-target')
    b, c = safe_rmtree(ne_target, "native-evidence-20261031/isolated-target")
    stage1_bytes += b
    stage1_files += c

    # 1.3 single-root extraction duplicate
    sr_ext = os.path.join(ULVO_ROOT, 'scripts', 'output', 'single-root-consolidation-independent-extraction-20261105')
    b, c = safe_rmtree(sr_ext, "single-root-consolidation-independent-extraction-20261105")
    stage1_bytes += b
    stage1_files += c

    # 1.4 single-root transaction fixtures
    sr_dir = os.path.join(ULVO_ROOT, 'scripts', 'output', 'single-root-consolidation-20261105')
    if os.path.exists(sr_dir):
        for t in [
            'transaction-fixtures', 'transaction-fixtures-r2', 'transaction-fixtures-final',
            'transaction-fixtures-qualified', 'transaction-fixtures-blocked-gate',
            'root-fixture', 'root-fixture-final', 'root-fixture-r2',
            'deployment', 'deployment-final', 'launcher-qualification'
        ]:
            b, c = safe_rmtree(os.path.join(sr_dir, t), f"single-root-consolidation-20261105/{t}")
            stage1_bytes += b
            stage1_files += c

    # 1.5 acceptance-harness-repair-20261106
    ah_dir = os.path.join(ULVO_ROOT, 'scripts', 'output', 'acceptance-harness-repair-20261106')
    if os.path.exists(ah_dir):
        for t in [
            'pair-fixtures', 'fresh-deployment-proposal', 'fresh-deployment-proposal-final',
            'fresh-deployment-proposal-r2', 'binding-ps51', 'binding-r2-ps51', 'binding-r3-ps51',
            'binding-r4-ps51', 'binding-r4-ps7', 'binding-r5-ps51', 'binding-r5-ps7',
            'full-ps51-space-Ω', 'full-r2-ps51-space-Ω', 'full-r2-ps7-space-Ω'
        ]:
            b, c = safe_rmtree(os.path.join(ah_dir, t), f"acceptance-harness-repair-20261106/{t}")
            stage1_bytes += b
            stage1_files += c

    # 1.6 approval-20261031
    ap_dir = os.path.join(ULVO_ROOT, 'scripts', 'output', 'approval-20261031')
    if os.path.exists(ap_dir):
        for t in ['archive-verification', 'archive-verification-absolute', 'webview-test-data']:
            b, c = safe_rmtree(os.path.join(ap_dir, t), f"approval-20261031/{t}")
            stage1_bytes += b
            stage1_files += c

    # 1.7 beta1-remediation-20261024
    b1_dir = os.path.join(ULVO_ROOT, 'scripts', 'output', 'beta1-remediation-20261024')
    if os.path.exists(b1_dir):
        for t in ['final-acceptance', 'final-r2-acceptance', 'preflight-acceptance']:
            b, c = safe_rmtree(os.path.join(b1_dir, t), f"beta1-remediation-20261024/{t}")
            stage1_bytes += b
            stage1_files += c

    # 1.8 adoption-repair-20261031
    ad_dir = os.path.join(ULVO_ROOT, 'scripts', 'output', 'adoption-repair-20261031')
    if os.path.exists(ad_dir):
        for t in ['archive-verification', 'final-verification']:
            b, c = safe_rmtree(os.path.join(ad_dir, t), f"adoption-repair-20261031/{t}")
            stage1_bytes += b
            stage1_files += c

    # 1.9 vault/scratch/exp_*
    scratch_dir = os.path.join(ULVO_ROOT, 'vault', 'scratch')
    if os.path.exists(scratch_dir):
        for item in os.listdir(scratch_dir):
            if item.startswith('exp_'):
                b, c = safe_rmtree(os.path.join(scratch_dir, item), f"vault/scratch/{item}")
                stage1_bytes += b
                stage1_files += c

    # STAGE 2: Cargo Target Pruning
    print("\n--- STAGE 2: Pruning Incremental Cache & Superseded Cargo Artifacts ---")
    stage2_bytes = 0
    stage2_files = 0

    # 2.1 Incremental cache
    inc_dir = os.path.join(ULVO_ROOT, 'target', 'debug', 'incremental')
    b, c = safe_rmtree(inc_dir, "target/debug/incremental")
    stage2_bytes += b
    stage2_files += c

    # 2.2 Superseded test binaries and rlibs in target/debug/deps
    deps_dir = os.path.join(ULVO_ROOT, 'target', 'debug', 'deps')
    if os.path.exists(deps_dir):
        for ext, desc in [('.exe', 'executables'), ('.rlib', 'rlib libraries'), ('.rmeta', 'rmeta metadata')]:
            groups = {}
            for ef in glob.glob(os.path.join(deps_dir, f'*{ext}')):
                base = os.path.basename(ef)
                parts = base.rsplit('-', 1)
                prefix = parts[0] if len(parts) == 2 else base
                mtime = os.path.getmtime(ef)
                sz = os.path.getsize(ef)
                if prefix not in groups:
                    groups[prefix] = []
                groups[prefix].append((mtime, ef, sz))
            for prefix, items in groups.items():
                if len(items) > 1:
                    items.sort(key=lambda x: x[0], reverse=True)
                    for mtime, old_path, sz in items[1:]:
                        sz1 = safe_remove_file(old_path, f"target/debug/deps/{os.path.basename(old_path)}")
                        stage2_bytes += sz1
                        stage2_files += 1
                        stem = os.path.splitext(old_path)[0]
                        for sc in ['.d', '.pdb']:
                            sidecar = stem + sc
                            if os.path.exists(sidecar):
                                sz2 = safe_remove_file(sidecar, f"target/debug/deps/{os.path.basename(sidecar)}")
                                stage2_bytes += sz2
                                stage2_files += 1

    # 2.3 Superseded build directories in target/debug/build
    build_dir = os.path.join(ULVO_ROOT, 'target', 'debug', 'build')
    if os.path.exists(build_dir):
        bgroups = {}
        for item in os.listdir(build_dir):
            ip = os.path.join(build_dir, item)
            if os.path.isdir(ip):
                parts = item.rsplit('-', 1)
                prefix = parts[0] if len(parts) == 2 else item
                mtime = os.path.getmtime(ip)
                if prefix not in bgroups:
                    bgroups[prefix] = []
                bgroups[prefix].append((mtime, ip))
        for prefix, items in bgroups.items():
            if len(items) > 1:
                items.sort(key=lambda x: x[0], reverse=True)
                for mtime, old_path in items[1:]:
                    b, c = safe_rmtree(old_path, f"target/debug/build/{os.path.basename(old_path)}")
                    stage2_bytes += b
                    stage2_files += c

    # 2.4 Unneeded debug root binaries
    for dbg_bin in ['ulvo-desktop.exe', 'ulvo-agent.exe']:
        dbg_path = os.path.join(ULVO_ROOT, 'target', 'debug', dbg_bin)
        if os.path.exists(dbg_path):
            sz = safe_remove_file(dbg_path, f"target/debug/{dbg_bin}")
            stage2_bytes += sz
            stage2_files += 1
            stem = os.path.splitext(dbg_path)[0]
            for sc in ['.d', '.pdb']:
                sidecar = stem + sc
                if os.path.exists(sidecar):
                    sz2 = safe_remove_file(sidecar, f"target/debug/{os.path.basename(sidecar)}")
                    stage2_bytes += sz2
                    stage2_files += 1

    # STAGE 3: Transparent NTFS Compression
    print("\n--- STAGE 3: Transparent NTFS Compression on Diagnostic Reports ---")
    dumps_to_compress = [
        os.path.join(ULVO_ROOT, 'scripts', 'output', 'single-root-consolidation-20261105', 'inventory-scoped-private.jsonl'),
        os.path.join(ULVO_ROOT, 'scripts', 'output', 'single-root-consolidation-20261105', 'inventory-private.jsonl'),
        os.path.join(ULVO_ROOT, 'scripts', 'output', 'single-root-consolidation-20261105', 'inventory-extra-private.jsonl'),
        os.path.join(ULVO_ROOT, 'scripts', 'output', 'single-root-consolidation-20261105', 'metadata-private-v2.sqlite'),
        os.path.join(ULVO_ROOT, 'scripts', 'output', 'single-root-consolidation-20261105', 'metadata-private.sqlite'),
        os.path.join(ULVO_ROOT, 'scripts', 'output', 'adoption-repair-20261031', 'rebuilt-desktop-imports.txt'),
        os.path.join(ULVO_ROOT, 'scripts', 'output', 'native-evidence-20261031', 'rust-tree.json')
    ]
    for dump in dumps_to_compress:
        if os.path.exists(dump):
            run_compact(dump)

    final_free = get_e_free_bytes()
    net_diff = final_free - initial_free
    print("\n" + "=" * 80)
    print("RECLAMATION SUMMARY")
    print("=" * 80)
    print(f"Initial E: Free Space: {initial_free:,} bytes ({initial_free/(1024**3):.3f} GiB / {initial_free/1e9:.3f} GB)")
    print(f"Final E: Free Space:   {final_free:,} bytes ({final_free/(1024**3):.3f} GiB / {final_free/1e9:.3f} GB)")
    print(f"Net Space Recovered:   {net_diff:,} bytes ({net_diff/(1024**3):.3f} GiB / {net_diff/1e9:.3f} GB)")
    print("=" * 80)

if __name__ == '__main__':
    main()
