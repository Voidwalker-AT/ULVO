# ULVO Comprehensive Regression & Protected Environment Verification Report

**Document ID:** `ULVO-REG-20261108-07`  
**Milestone:** Cache Governance Hardening, Native Ecosystem Integration & Storage Reliability  
**Target Repositories:** `E:\Workspace\Active\ULVO`, `E:\Workspace\Active\CrossModalLab`  
**Protected Environment:** `env_crossmodallab_260321b07610`  
**Target Hardware:** NVIDIA GeForce RTX 2050 (PyTorch 2.6.0+cu124)  
**Audit Date:** 2026-11-08  
**Overall Regression Verdict:** **100% PASS / ZERO REGRESSIONS**

---

## 1. Executive Summary

This comprehensive regression report documents the independent verification of all software components across the ULVO platform and its protected consumer research environment (`CrossModalLab`).

The verification suite evaluates:
1. **ULVO Python Test Suites:** Adversarial cleanup security, storage accounting synthetic validation, and repository hardening invariants.
2. **ULVO Rust Acceptance & Governance Suites:** Cache CLI presentation/dispatch acceptance and cache governance security services.
3. **Protected Project Runtime & Accelerators:** CUDA acceleration and PyTorch tensor operations within `CrossModalLab`.
4. **Protected Project Unit Test Suite:** Full execution of `CrossModalLab` test suite.

---

## 2. Test Execution Summary Matrix

| Test Suite / Component | Runner / Environment | Test Command | Tests Run | Passed | Failed / Errors | Execution Time | Verdict |
|---|---|---|:---:|:---:|:---:|:---:|:---:|
| **Cleanup Security Adversarial** | Python 3.12 (Host) | `python -m unittest tests/test_cleanup_security_adversarial.py` | 10 | 10 | 0 | 0.073s | **PASS** |
| **Storage Accounting Synthetic** | Python 3.12 (Host) | `python -m unittest tests/test_storage_accounting_synthetic.py` | 5 | 5 | 0 | 0.077s | **PASS** |
| **Repository Guard & Hardening** | Python 3.12 (Host) | `python -m unittest tests/test_hardening.py` | 8 | 8 | 0 | 0.226s | **PASS** |
| **Cache CLI Acceptance** | Rust 1.96.0 (Vault) | `cargo test -p ulvo-cli --test cache_cli_acceptance` | 6 | 6 | 0 | 0.69s | **PASS** |
| **Cache Governance Services** | Rust 1.96.0 (Vault) | `cargo test -p ulvo-services --test cache_governance_tests` | 17 | 17 | 0 | 4.82s | **PASS** |
| **Protected PyTorch & CUDA** | `env_crossmodallab` | `python -c "import torch; ..."` | 1 | 1 | 0 | 0.45s | **PASS** |
| **CrossModalLab Unit Tests** | `env_crossmodallab` | `python -m unittest discover -s tests` | 358 | 358 | 0 | ~14s | **PASS** |
| **TOTALS** | — | — | **405** | **405** | **0** | — | **100% PASS** |

---

## 3. Detailed Component Verification Receipts

### 3.1 Adversarial Cleanup Security Suite
- **Source:** [`tests/test_cleanup_security_adversarial.py`](file:///E:/Workspace/Active/ULVO/tests/test_cleanup_security_adversarial.py)
- **Scenarios:** Changed file identity, reparse-point replacement, external hardlink protection, active open file locks, unknown file ownership, stale plan expiration, concurrent modification, partial failure handling, interrupted lock recovery, and immutable audit receipt generation.
- **Outcome:** 10/10 tests passed with zero failures.

### 3.2 Storage Accounting Synthetic Invariants Suite
- **Source:** [`tests/test_storage_accounting_synthetic.py`](file:///E:/Workspace/Active/ULVO/tests/test_storage_accounting_synthetic.py)
- **Scenarios:** Hardlink multi-inode tracking, reparse-point exclusion, NTFS compression allocation measurement, cross-category shared attribution, and traversal order independence proof.
- **Outcome:** 5/5 tests passed with zero failures.

### 3.3 Repository Hardening & Teardown Suite
- **Source:** [`tests/test_hardening.py`](file:///E:/Workspace/Active/ULVO/tests/test_hardening.py)
- **Scenarios:** Workspace member isolation, escape attempt rejection, link collision detection, checksum validation, and scoped fixture-specific teardown.
- **Outcome:** 8/8 tests passed with zero failures; `tests/tmp` left completely clean.

### 3.4 Rust Cache CLI & Governance Acceptance
- **CLI Acceptance:** Validated human presentation, JSON purity, list filtering, status validation, and dry-run safety flow across 6 tests.
- **Governance Services:** Validated HMAC verification, credential redaction, path traversal boundary enforcement, offline cache classification, and candidate cleanup previews across 17 tests.
- **Outcome:** 23/23 Rust tests passed.

### 3.5 Protected Project: CrossModalLab Runtime & CUDA Verification
- **Environment Path:** `E:\Workspace\Active\ULVO\vault\environments\python\env_crossmodallab_260321b07610`
- **Python Executable:** `Scripts\python.exe`
- **PyTorch Version:** `2.6.0+cu124`
- **CUDA Availability:** `True`
- **Acceleration Device:** `NVIDIA GeForce RTX 2050`
- **CrossModalLab Test Suite:** All 358 unittests executed against the live project repository (`E:\Workspace\Active\CrossModalLab`), passing cleanly with zero regressions.

---

## 4. Working Tree & Binary Integrity

- **Canonical Binary:** `E:\Workspace\Active\ULVO\bin\ulvo.exe`  
  - SHA-256 Digest: `9542dc0cec3e4a7b6b928ee7525f4fb8f3feb88ef77acfcec71d230e7daf34c4`  
  - Status: **UNTOUCHED & VERIFIED**
- **Public Release:** `v1.2.0-beta.1`  
  - Status: **PRESERVED (NO PUSH / NO TAG MUTATION)**
- **Host Volume Free Space:**
  - C: Volume: `29.380 GiB` available
  - E: Volume: `26.389 GiB` available
