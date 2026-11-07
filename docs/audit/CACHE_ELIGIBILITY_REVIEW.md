# ULVO Cache Eligibility & Classification Review

**Status:** APPROVED & VERIFIED  
**Date:** 2026-11-07  
**Branch:** `codex/cache-governance-hardening-qualification`  
**Commit:** `78b3e0c`  
**Auditor:** Specialized Cybersecurity & Systems Engineering Reviewer  

---

## 1. Scope & Objective

The ULVO storage subsystem manages heterogeneous caching layers across Python (uv), Rust (cargo), toolchains (MSYS2), Content-Addressable Storage (CAS), and project runtime environments.

An incorrect classification of disposable storage can compromise:
1. **Offline Reproducibility**: Destroying downloaded artifacts necessary to recreate project environments without an internet connection.
2. **Project Isolation & Stability**: Accidentally pruning active runtime wheels or hardlinked package binaries.
3. **External Package Manager Integrity**: Interfering with developer-managed caches outside ULVO's explicit ownership boundary.

This document reviews every cache category, documents the semantic reclassification implemented in `crates/ulvo-services/src/cache_governance.rs`, and verifies compliance with ULVO's foundational invariants.

---

## 2. Comprehensive Cache Classification Matrix

| Cache Category | Filesystem Location (Relative to Vault) | Previous Classification | Hardened Classification | `is_disposable` | Automated Cleanup Eligibility | Rationale & Safety Invariant |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **uv Archive Unpack** | `packages/python/uv-cache/archive-v0` | `UlvoOwnedDisposable` | `UlvoOwnedDisposable` | **`true`** | **ELIGIBLE** (Conditional) | Transient zip unpack scratch files. Eligible for cleanup **only** if all files have NTFS `link_count == 1` and are unreferenced by active environments. |
| **uv Wheels Cache** | `packages/python/uv-cache/wheels-v7` | `UlvoOwnedDisposable` | **`UlvoOwnedShared`** | **`false`** | **PROTECTED (BLOCKED)** | Built and downloaded wheels. Critical for offline environment re-materialization and avoiding redundant compilation of C-extensions. |
| **uv Source Dists** | `packages/python/uv-cache/sdists-v10` | `UlvoOwnedDisposable` | **`UlvoOwnedShared`** | **`false`** | **PROTECTED (BLOCKED)** | Downloaded source distribution archives (`.tar.gz`, `.zip`). Essential for reproducible builds and auditability. |
| **uv Simple Index** | `packages/python/uv-cache/simple-v26` | `UlvoOwnedDisposable` | **`UlvoOwnedShared`** | **`false`** | **PROTECTED (BLOCKED)** | PyPI index metadata and release hashes. Essential for offline dependency resolution without network round-trips. |
| **uv Git Clones** | `packages/python/uv-cache/git-v1` | `UlvoOwnedDisposable` | **`UlvoOwnedShared`** | **`false`** | **PROTECTED (BLOCKED)** | Local mirrors of git repository dependencies. Deletion breaks offline builds of git-pinned packages. |
| **Cargo Registry** | `runtimes/rust/cargo/registry` | `BuildIntermediates` | **`ExternalPackageManager`** | **`false`** | **PROTECTED (BLOCKED)** | Managed by `cargo` toolchain. External ecosystem boundary; ULVO must not perform uncoordinated deletions. |
| **ULVO Scratch** | `scratch/` | `UlvoOwnedDisposable` | `UlvoOwnedDisposable` | **`true`** | **ELIGIBLE** | Ephemeral process scratch space and test fixtures. Fully disposable. |
| **Active Virtual Envs**| `environments/python/` | `ActiveEnvironment` | `ActiveEnvironment` | **`false`** | **PROTECTED (BLOCKED)** | Contains operational project runtimes (e.g., `env_crossmodallab_260321b07610`). Immutable to cache operations. |
| **Content Addressed** | `cas/` | `SharedStore` | `SharedStore` | **`false`** | **PROTECTED (BLOCKED)** | Single-instance storage objects deduplicating project files. Managed exclusively via CAS Garbage Collection. |

---

## 3. Deep Dive: Offline Reproducibility Protection

### 3.1 The Vulnerability in Pre-Hardened Classification
In earlier development versions of `cache_governance.rs`, any directory under `packages/python/uv-cache` that did not possess active hardlinks into project environments was treated as candidate disposable storage.

Under that regime:
- A user running `ulvo cache clear --all --apply` on an air-gapped laptop or offline workstation would wipe `wheels-v7`, `sdists-v10`, and `simple-v26`.
- Subsequent `ulvo run` or environment re-provisioning would fail with DNS or HTTP resolution errors, destroying the developer's ability to work offline.

### 3.2 The Hardened Solution
In `crates/ulvo-services/src/cache_governance.rs`, subdirectories under `uv-cache` are now explicitly evaluated by directory name:
```rust
let (is_disposable, active_references, kind) = match name.as_str() {
    "archive-v0" => (true, 0, CacheKind::UlvoOwnedDisposable),
    "wheels-v7" | "sdists-v10" | "simple-v26" | "git-v1" => {
        (false, 1, CacheKind::UlvoOwnedShared)
    }
    _ => (false, 1, CacheKind::UlvoOwnedShared),
};
```
- Non-archive subdirectories are categorized as `UlvoOwnedShared`.
- `is_disposable` is locked to `false`.
- `active_references` is reported as `1` (indicating shared system reference).
- They are completely omitted from cleanup plan candidates (`total_disposable` remains strictly scoped to unreferenced `archive-v0` and `scratch/`).

---

## 4. External Package Manager Demarcation

Cargo crate caches (`runtimes/rust/cargo/registry`) and MSYS2 pacman caches are now classified as `ExternalPackageManager`.

### Governance Rule
ULVO respects toolchain authority:
- ULVO provides hosting and path sandboxing for toolchains, but does not manipulate internal index files, `.crate` archives, or lockfile states of external tooling without explicit upstream commands (e.g. `cargo clean`).
- By declaring `is_disposable = false` and `kind = ExternalPackageManager`, the cache planner informs the user of storage utilization without staging automatic deletions.

---

## 5. Verification & Test Evidence

The hardened classification was verified via unit and regression tests:
1. `test_offline_cache_classification_shared_not_disposable` in `crates/ulvo-services/tests/cache_governance_tests.rs`:
   - Creates a synthetic vault containing `wheels-v7`, `sdists-v10`, `simple-v26`, `git-v1`, and `archive-v0`.
   - Runs `list_caches`.
   - Asserts `wheels-v7`, `sdists-v10`, `simple-v26`, and `git-v1` report `is_disposable == false` and `kind == CacheKind::UlvoOwnedShared`.
   - Generates a cleanup plan with `plan_cleanup(vault, Duration::from_secs(3600))`.
   - Asserts `plan.candidates` contains **zero** entries for shared caches, and includes **only** `archive-v0`.
   - Result: **PASSED**.
