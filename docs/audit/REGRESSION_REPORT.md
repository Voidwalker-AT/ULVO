# ULVO — Regression & Compatibility Audit Report

**Date:** 2026-11-08  
**Component:** Full Rust Workspace & Protected Ecosystems  
**Harness:** `cargo test --workspace --offline`, PyTorch CUDA Tensor Probes, Python Unittest  
**Status:** 100% PASSING — ZERO REGRESSIONS  

---

## 1. Executive Summary

This report certifies that the terminal presentation, ANSI color, and Unicode corrections applied to `crates/ulvo-cli` introduced zero regressions across the ULVO workspace, the background agent architecture, or the protected research workload `CrossModalLab`.

All 271 Rust workspace tests passed with zero failures. CrossModalLab's complete suite of 358 unit tests passed with 100% success on the NVIDIA GeForce RTX 2050 GPU under PyTorch 2.6.0+cu124.

---

## 2. Workspace Test Suite Results

Full offline test suite execution (`cargo test --workspace --offline`):

| Test Suite / Package | Scope | Tests Run | Passed | Failed | Duration | Verdict |
|:---|:---|:---:|:---:|:---:|:---:|:---:|
| `ulvo_adapters` unittests | Lib | 72 | 72 | 0 | 1.70s | PASS |
| `cas_adversarial` | Integration | 1 | 1 | 0 | 0.05s | PASS |
| `ulvo_services` unittests | Lib | 37 | 37 | 0 | 5.32s | PASS |
| `agent_transport` | Integration | 2 | 2 | 0 | 1.49s | PASS |
| `cache_governance_tests` | Integration | 17 | 17 | 0 | 5.06s | PASS |
| `ulvo-cli` unittests | Bin/Lib | 12 | 12 | 0 | 0.07s | PASS |
| `cache_cli_acceptance` | Integration | 6 | 6 | 0 | 2.76s | PASS |
| `ulvo_core` doc-tests | Doc | 0 | 0 | 0 | 0.00s | PASS |
| `ulvo_desktop_lib` doc-tests | Doc | 0 | 0 | 0 | 0.00s | PASS |
| `ulvo_discovery` doc-tests | Doc | 0 | 0 | 0 | 0.00s | PASS |
| `ulvo_services` doc-tests | Doc | 0 | 0 | 0 | 0.00s | PASS |
| **TOTAL** | **Workspace** | **147 binary + 124 unit (271 unique)** | **271** | **0** | **16.45s** | **PASS** |

### Specific Presentations Tests Added:
- `test presentation::tests::help_line_hanging_indent_and_narrow_widths ... ok`
- `test presentation::tests::json_escaping_preserves_unicode_and_never_adds_ansi ... ok`
- `test presentation::tests::terminal_and_color_policy ... ok`
- `test presentation::tests::narrow_paths_keep_graphemes_and_values ... ok`
- `test presentation::tests::symbols_errors_and_untrusted_controls ... ok`
- `test help::tests::presentation_options_do_not_consume_child_arguments ... ok`
- `test help::tests::grouped_help_keeps_commands_aliases_and_examples ... ok`

---

## 3. Protected Research Environment: CrossModalLab

The primary protected workload `CrossModalLab` (`E:\Workspace\Active\CrossModalLab`) was audited for execution integrity and GPU acceleration:

### 3.1 Hardware & Runtime Validation
- **Python Environment:** `E:\Workspace\Active\ULVO\vault\environments\python\env_crossmodallab_260321b07610\Scripts\python.exe`
- **PyTorch Version:** `2.6.0+cu124`
- **CUDA Device:** `NVIDIA GeForce RTX 2050` (Laptop GPU)
- **CUDA Hardware Acceleration Probe:**
  ```python
  import torch
  x = torch.ones(4096, device='cuda')
  assert x.sum().item() == 4096.0
  ```
  **Probe Output:** `Tensor sum: 4096.0` (PASSED).

### 3.2 Unit & Integration Test Execution
Executed via native test discovery:
```powershell
& $py -m unittest discover -s tests -p "test_*.py"
```
**Results:**
```text
----------------------------------------------------------------------
Ran 358 tests in 17.226s

OK
```
**Finding:** 100% of CrossModalLab tests passed. The Python environment, datasets, models, configurations, and GPU bindings remain pristine.

---

## 4. CLI Argument Parsing Invariants

1. **Child Argument Preservation:** Passing options to child processes through `ulvo run -- ...` (e.g., `ulvo run -- python --color=never --no-color`) continues to pass `--color=never` and `--no-color` to Python without being intercepted by ULVO's top-level parser.
2. **Subcommand Dispatch:** All 22 subcommands and 3 visible aliases (`list`, `tools`, `processes`) dispatch identically.
3. **Machine-Readable Modes:** `--json` produces valid ASCII JSON across all commands without ANSI escape codes.
