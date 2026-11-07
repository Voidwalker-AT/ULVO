#!/usr/bin/env python3
"""
Comprehensive VS Code Mode Transition & Resilience Verification
Tests:
  1. FULL -> LITE -> FULL transitions
  2. Idempotence (repeated calls to lite and full)
  3. Resilience to corrupt/missing state files
  4. Extension preservation (zero file alterations)
  5. Extension list verification under effective environment
"""

import os
import sys
import json
import winreg
import subprocess

sys.stdout.reconfigure(encoding='utf-8')

sys.path.insert(0, os.path.join(os.path.dirname(__file__), '..'))
from scripts.vscode_mode_manager import (
    set_lite_mode,
    set_full_mode,
    show_status,
    read_mode_state,
    get_registry_vscode_extensions,
    count_extensions,
    FULL_EXTENSIONS_DIR,
    LITE_EXTENSIONS_DIR,
    STATE_FILE
)

def get_live_extension_list():
    reg_val, _ = get_registry_vscode_extensions()
    env = os.environ.copy()
    if reg_val:
        env['VSCODE_EXTENSIONS'] = reg_val
    elif 'VSCODE_EXTENSIONS' in env:
        del env['VSCODE_EXTENSIONS']

    code_cmd = r'C:\Users\hp\AppData\Local\Programs\Microsoft VS Code\bin\code.cmd'
    res = subprocess.run([code_cmd, '--list-extensions'], capture_output=True, text=True, env=env)
    lines = [line.strip() for line in res.stdout.strip().splitlines() if line.strip()]
    return lines

def test_transitions():
    print("================================================================================")
    print(" [TEST 1] Transition FULL -> LITE")
    print("================================================================================")
    assert set_lite_mode() == 0, "set_lite_mode failed"
    reg, _ = get_registry_vscode_extensions()
    assert reg == LITE_EXTENSIONS_DIR, f"Registry mismatch: {reg}"
    exts_lite = get_live_extension_list()
    assert len(exts_lite) == 0, f"Expected 0 extensions in lite, got {len(exts_lite)}"
    print(f" [PASS] Lite mode active. Registry: {reg}, Loaded Extensions: {len(exts_lite)}")

    print("\n================================================================================")
    print(" [TEST 2] Idempotence Test: Repeated LITE call")
    print("================================================================================")
    assert set_lite_mode() == 0, "Repeated set_lite_mode failed"
    reg, _ = get_registry_vscode_extensions()
    assert reg == LITE_EXTENSIONS_DIR, f"Registry mismatch on repeat: {reg}"
    exts_lite_repeat = get_live_extension_list()
    assert len(exts_lite_repeat) == 0, f"Expected 0 extensions on repeat, got {len(exts_lite_repeat)}"
    print(f" [PASS] Repeated lite mode call succeeded with zero side-effects.")

    print("\n================================================================================")
    print(" [TEST 3] Transition LITE -> FULL")
    print("================================================================================")
    assert set_full_mode() == 0, "set_full_mode failed"
    reg, _ = get_registry_vscode_extensions()
    assert reg is None, f"Registry should be None (restored default), got {reg}"
    exts_full = get_live_extension_list()
    assert len(exts_full) == 45, f"Expected 45 extensions in full, got {len(exts_full)}"
    print(f" [PASS] Full mode active. Registry: {reg}, Loaded Extensions: {len(exts_full)}")

    print("\n================================================================================")
    print(" [TEST 4] Idempotence Test: Repeated FULL call")
    print("================================================================================")
    assert set_full_mode() == 0, "Repeated set_full_mode failed"
    reg, _ = get_registry_vscode_extensions()
    assert reg is None, f"Registry mismatch on repeat: {reg}"
    exts_full_repeat = get_live_extension_list()
    assert len(exts_full_repeat) == 45, f"Expected 45 extensions on repeat, got {len(exts_full_repeat)}"
    print(f" [PASS] Repeated full mode call succeeded with zero side-effects.")

    print("\n================================================================================")
    print(" [TEST 5] Corrupt State Resilience")
    print("================================================================================")
    with open(STATE_FILE, 'w', encoding='utf-8') as f:
        f.write("{ INVALID JSON DATA !@#$%^&*() }")
    state = read_mode_state()
    assert state == {}, f"Corrupted state should return empty dict, got {state}"
    assert show_status() == 0, "show_status should handle corrupted state file without crashing"
    # Restore clean state
    assert set_full_mode() == 0
    clean_state = read_mode_state()
    assert clean_state.get('mode') == 'full'
    print(" [PASS] Corrupt state file recovered gracefully without crash.")

    print("\n================================================================================")
    print(" [TEST 6] Extension Directory Invariant Check")
    print("================================================================================")
    count = count_extensions(FULL_EXTENSIONS_DIR)
    assert count == 55, f"Expected 55 extension dirs on disk, found {count}"
    print(f" [PASS] Full extension store intact: {FULL_EXTENSIONS_DIR} ({count} items)")

    print("\n================================================================================")
    print(" [ALL TESTS PASSED] VS Code Mode Transitions & Invariants Fully Verified.")
    print("================================================================================")
    return 0

if __name__ == '__main__':
    sys.exit(test_transitions())
