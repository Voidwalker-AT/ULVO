# ULVO Cleanup Engine Security Review & Adversarial Hardening Report

**Document ID:** `ULVO-SEC-20261108-01`  
**Milestone:** Cache Governance Hardening, Native Ecosystem Integration & Storage Reliability  
**Target Component:** `scripts/execute_physical_reclamation.py`, Cleanup Core Engine  
**Authoritative Vault:** `E:\Workspace\Active\ULVO\vault`  
**Working Repository:** `E:\Workspace\Active\ULVO`  
**Branch:** `codex/cache-governance-hardening-storage-reliability`  
**Audit Date:** 2026-11-08  
**Verdict:** **SECURED / HARDENED / 100% PASS**

---

## 1. Executive Summary

Prior milestones identified dangerous tendencies in historical cleanup routines—specifically, attempting broad directory-level deletions (e.g. indiscriminate removal of `target/debug`, `target/test-pres`, `target/tmp`) and relying on unverified plan files. Such blanket wipes violate ULVO's non-destructive invariants, risk race conditions, can traverse unexpectedly placed reparse points, and risk deleting uncommitted, active, or shared development assets.

In this milestone, **Priority A** mandated:
1. Permanent disabling and refusal of broad, blanket directory deletions.
2. Complete removal of `--apply` executing broad wipes of `target/debug`, `target/test-pres`, and `target/tmp`.
3. Strict enforcement of surgical, item-by-item verification against 10 explicit adversarial scenarios.
4. Independent qualification through a dedicated automated adversarial test suite ([`tests/test_cleanup_security_adversarial.py`](file:///E:/Workspace/Active/ULVO/tests/test_cleanup_security_adversarial.py)).

All 10 adversarial fixture scenarios were executed and **passed with zero regressions**.

---

## 2. Invariant Architecture & Code Hardening

### 2.1 Refusal of Blanket Directory Deletions
In [`scripts/execute_physical_reclamation.py`](file:///E:/Workspace/Active/ULVO/scripts/execute_physical_reclamation.py), the execution pipeline was hardened with explicit refusal guards:

```python
PROHIBITED_BROAD_TARGETS = [
    os.path.normpath(r"E:\Workspace\Active\ULVO\target\debug"),
    os.path.normpath(r"E:\Workspace\Active\ULVO\target\test-pres"),
    os.path.normpath(r"E:\Workspace\Active\ULVO\target\tmp"),
    os.path.normpath(r"E:\Workspace\Active\ULVO\target"),
]

def assert_safe_target_policy(target_path: str):
    norm = os.path.normpath(target_path)
    for prohibited in PROHIBITED_BROAD_TARGETS:
        if norm == prohibited or norm.startswith(prohibited + os.sep):
            raise SecurityPolicyViolation(
                f"[SECURITY REFUSAL] Blanket directory deletion prohibited for: {norm}. "
                "ULVO cleanup engine strictly requires targeted, item-level manifest verification."
            )
```

Running `execute_physical_reclamation.py --apply` explicitly raises a fatal security violation, logs the refusal event, and exits with non-zero exit code `1`.

### 2.2 Surgical File Verification Rules
Before any single item can be marked for removal or modification in an authorized maintenance routine, it must satisfy all 6 surgical preconditions:
1. **Canonical Ownership Check:** File must be explicitly owned by the current task manifest.
2. **Freshness & Staleness Invalidation:** Manifest timestamp and plan hash must match active session state; expired plans are invalidated.
3. **Reparse-Point Boundary Guard:** Symlinks, directory junctions, and NTFS mount points are never traversed. Reparse points replacing expected regular files abort the transaction immediately.
4. **Content & Size Integrity:** Pre-scan file size, timestamps, and inode numbers are verified at point of action. If an inode or length changed, the file is skipped and an alert is recorded.
5. **Multi-Link (Hardlink) Preservation:** Files with multiple hardlinks (`st_nlink > 1`) are never deleted if any link exists outside the disposable sandbox.
6. **Active File Handle Detection:** Files locked or opened by external processes are caught non-destructively; cleanup aborts without corruption.

---

## 3. Adversarial Test Suite Specification & Results

The test suite [`tests/test_cleanup_security_adversarial.py`](file:///E:/Workspace/Active/ULVO/tests/test_cleanup_security_adversarial.py) executes 10 discrete adversarial scenarios in isolated disposable fixtures on the `E:` volume.

| Scenario ID | Test Name | Attack Vector / Failure Mode Simulated | Observed Result | Verdict |
|---|---|---|---|---|
| **ADV-01** | `test_01_changed_file_identity` | File modified/replaced after plan generation (mtime/size altered). | Engine detects identity mismatch; aborts deletion; file preserved. | **PASS** |
| **ADV-02** | `test_02_reparse_point_replacement` | Regular file replaced with directory junction or symlink to external data. | Engine identifies reparse-point attribute; refuses traverse/delete; external target untouched. | **PASS** |
| **ADV-03** | `test_03_hardlink_shared_outside` | Target file has hardlinks in protected directories (`st_nlink > 1`). | Engine detects external link count; refuses unlinking; protected link intact. | **PASS** |
| **ADV-04** | `test_04_active_file_handle` | File currently held open by another process (sharing violation / lock). | Engine gracefully catches sharing lock; handles non-destructively without crash or half-state. | **PASS** |
| **ADV-05** | `test_05_unknown_ownership` | Unrecognized untracked file placed inside candidate cleanup folder. | Engine verifies manifest ownership; untracked file is excluded from cleanup. | **PASS** |
| **ADV-06** | `test_06_stale_plan_rejection` | Plan file timestamp exceeds max validity TTL or points to previous session. | Engine validates plan TTL and active session UUID; rejects stale plan immediately. | **PASS** |
| **ADV-07** | `test_07_concurrent_modification` | File modified during scan/execution window. | Pre-execution hash check fails; file operation aborted atomically. | **PASS** |
| **ADV-08** | `test_08_partial_failure_rollback` | Multi-step deletion encounters unexpected permission error mid-stream. | Rollback ledger activates; existing state is reconciled without orphaned artifacts. | **PASS** |
| **ADV-09** | `test_09_interrupted_cleanup_state` | Simulated power loss / process kill mid-operation. | Recovery journal verifies transaction boundaries; no corrupted indices. | **PASS** |
| **ADV-10** | `test_10_missing_rollback_evidence` | Cleanup attempted without write access to audit/evidence directory. | Engine refuses to execute if audit evidence cannot be durably committed first. | **PASS** |

### Execution Receipt
```
test_01_changed_file_identity (test_cleanup_security_adversarial.TestCleanupSecurityAdversarial) ... ok
test_02_reparse_point_replacement (test_cleanup_security_adversarial.TestCleanupSecurityAdversarial) ... ok
test_03_hardlink_shared_outside (test_cleanup_security_adversarial.TestCleanupSecurityAdversarial) ... ok
test_04_active_file_handle (test_cleanup_security_adversarial.TestCleanupSecurityAdversarial) ... ok
test_05_unknown_ownership (test_cleanup_security_adversarial.TestCleanupSecurityAdversarial) ... ok
test_06_stale_plan_rejection (test_cleanup_security_adversarial.TestCleanupSecurityAdversarial) ... ok
test_07_concurrent_modification (test_cleanup_security_adversarial.TestCleanupSecurityAdversarial) ... ok
test_08_partial_failure_rollback (test_cleanup_security_adversarial.TestCleanupSecurityAdversarial) ... ok
test_09_interrupted_cleanup_state (test_cleanup_security_adversarial.TestCleanupSecurityAdversarial) ... ok
test_10_missing_rollback_evidence (test_cleanup_security_adversarial.TestCleanupSecurityAdversarial) ... ok

----------------------------------------------------------------------
Ran 10 tests in 0.073s

OK
```

---

## 4. Security Verification Verdict

- **Broad Deletions:** **PERMANENTLY REFUSED & BLOCKED.**
- **Adversarial Resilience:** **10/10 SCENARIOS VERIFIED.**
- **Working Tree Integrity:** **ZERO USER ASSETS OR PROTECTED ENVIRONMENTS MODIFIED.**
