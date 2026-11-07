# ULVO Storage Growth Prevention & Test Teardown Governance Report

**Document ID:** `ULVO-GRO-20261108-06`  
**Milestone:** Cache Governance Hardening, Native Ecosystem Integration & Storage Reliability  
**Target Policies:** Test Fixture Lifecycles, Build Artifact Controls, Teardown Isolation  
**Audit Date:** 2026-11-08  
**Governance Status:** **HARDENED & ENFORCED**

---

## 1. Executive Summary

A major cause of storage instability and unrepeatable test runs in prior development phases was unsafe teardown practices and unconstrained build artifact accumulation:
1. **Shared Directory Wipes:** Test suites like `tests/test_hardening.py` previously attempted to execute `shutil.rmtree(TEST_TMP_ROOT)` in `tearDownClass`. This obliterated concurrent test artifacts, failed whenever another test held an open file, or left unmanaged debris behind upon early exit.
2. **Blanket Target Deletions:** Cleanup scripts previously attempted to recover space by deleting entire `target/` directories, destroying cached build artifacts and forcing massive 10–15 minute recompilations.
3. **Unbounded Fixture Leaks:** Tests creating temporary directories without strict context management leaked hundreds of megabytes into `tests/tmp` or `%TEMP%`.

In **Priority F**, comprehensive engineering rules were codified and verified to permanently prevent unintentional storage growth and guarantee clean, deterministic test executions.

---

## 2. Surgical Fixture Lifecycle Governance

### 2.1 Owned-Directory Teardown Pattern
In [`tests/test_hardening.py`](file:///E:/Workspace/Active/ULVO/tests/test_hardening.py), teardown logic was refactored:

```python
class TestHardeningSuite(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.session_uuid = uuid.uuid4().hex[:8]
        # Fixture directory is strictly scoped to this specific test class invocation
        cls.fixture_dir = os.path.join(TEST_TMP_ROOT, f"hardening_fixture_{cls.session_uuid}")
        os.makedirs(cls.fixture_dir, exist_ok=True)

    @classmethod
    def tearDownClass(cls):
        # HARDENED: Only delete this specific class fixture directory.
        # NEVER delete the shared TEST_TMP_ROOT or unowned siblings.
        if os.path.exists(cls.fixture_dir):
            shutil.rmtree(cls.fixture_dir, ignore_errors=True)
```

### Verification
- Tested with `python -m unittest discover -s tests -p "test_hardening.py"`: **8/8 tests passed in 0.226s**.
- Post-test filesystem inspection: `tests/tmp` exists but is completely empty; zero leaked fixtures or locks.

### 2.2 Synthetic Isolation in New Test Suites
Both new test suites introduced in this milestone follow this strict pattern:
- [`tests/test_cleanup_security_adversarial.py`](file:///E:/Workspace/Active/ULVO/tests/test_cleanup_security_adversarial.py): Uses `tempfile.mkdtemp(prefix='ulvo_adv_sec_', dir=...)`, teardown cleans only `self.fixture_dir`.
- [`tests/test_storage_accounting_synthetic.py`](file:///E:/Workspace/Active/ULVO/tests/test_storage_accounting_synthetic.py): Uses `tempfile.mkdtemp(prefix='ulvo_synth_acct_', dir=...)`, teardown cleans only `self.fixture_dir`.

---

## 3. Prohibition of Blanket Target Deletions

### 3.1 Cargo Target Protection
The `target/` directory houses incremental compilation artifacts, debug symbols, and intermediate crates. 
- **The Rule:** Automated cleanup scripts are **strictly prohibited** from performing blanket deletions of `target/`, `target/debug`, `target/tmp`, or `target/test-pres`.
- **Enforcement:** [`scripts/execute_physical_reclamation.py`](file:///E:/Workspace/Active/ULVO/scripts/execute_physical_reclamation.py) explicitly contains `PROHIBITED_BROAD_TARGETS` guards. Any call targeting these broad paths raises `SecurityPolicyViolation` and exits with code `1`.
- **Controlled Recompilation:** When build artifacts must be trimmed, developers or automated tools must use fine-grained, native Cargo commands (`cargo clean -p <crate>`, `cargo clean --doc`), never `rmdir /s /q target`.

---

## 4. Workstation Storage Invariants & Volume Thresholds

To prevent silent drive exhaustion, the following thresholds are continuously audited:

| Volume | Minimum Acceptable Free Space | Current Observed Free Space (2026-11-08) | Health Status |
|---|:---:|:---:|:---:|
| **C: Volume** | 15.000 GiB | **29.380 GiB** | **HEALTHY** |
| **E: Volume** | 15.000 GiB | **26.389 GiB** | **HEALTHY** |

### Continuous Safeguards
1. **Offline Resolution Invariant:** Vault Cargo and pip commands must resolve offline to avoid downloading duplicate packages or toolchains to the `C:` user profile.
2. **Reparse Point Boundary Checking:** All disk analyzers and cleanup tools must ignore directory junctions and symlinks, preventing unintended recursion into external drives or user profiles.
3. **Hardlink Integrity:** Environment packages hardlinked to authoritative package stores must be preserved to prevent breaking operational Conda/PyTorch runtimes.
