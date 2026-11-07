# Cache Ownership & Cleanup Eligibility Matrix

**Linage:** `codex/safe-cache-reclamation-audit-logging`  
**Commit:** `4a55fa7`  
**Date:** 2026-11-07  
**Status:** IMPLEMENTED & VERIFIED  

---

## 1. Governance Principles & Invariants

ULVO classifies every workstation storage asset into one of eight formal resource classes (`CacheResourceClass`). To guarantee absolute safety and protect development environments:

1. **Conservative Refusal:** Only resources explicitly classified as `UlvoOwnedDisposable` are eligible for cleanup.
2. **Hardlink Invariant:** A file or directory candidate is **NEVER** eligible if any file within it has an NTFS hardlink count greater than 1 (`nNumberOfLinks > 1`). An unshared file has `nNumberOfLinks == 1`.
3. **Missing Project Directory Invariant:** A missing or temporarily unmounted project directory is **NEVER** interpreted as proof that its managed environment is abandoned.
4. **Active Environment Immunity:** Active environments (such as CrossModalLab's `env_crossmodallab_260321b07610`) are immune from `ulvo cache clear` and `ulvo cache clear --all`.
5. **Shared Package Immunity:** Backing wheels (`wheels-v7`), source distributions (`sdists-v10`), simple index metadata (`simple-v26`), and Git clones (`git-v1`) are classified as `UlvoOwnedShared` and are immune from default automated cache deletion.

---

## 2. Resource Classification Matrix

| Resource Directory / Category | Resource Class | Default Scope (`clear`) | All Scope (`clear --all`) | Hardlink Safety Rule | Offline Rebuild Impact & Isolation Policy |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `vault/cache/uv/archive-v0/` (Unreferenced) | `UlvoOwnedDisposable` | **ELIGIBLE** | **ELIGIBLE** | **Mandatory Link Count == 1** across 100% of candidate files. | **Low.** Downloaded archives of already-installed or temporary packages. Can be re-fetched if needed. |
| `vault/cache/uv/archive-v0/` (Referenced) | `UlvoOwnedShared` | **IMMUNE** | **IMMUNE** | Hardlink count > 1 means actively shared by materialized environment. | **Critical.** Deleting or unlinking breaks running environments. |
| `vault/scratch/` | `UlvoOwnedDisposable` | **IMMUNE** | **ELIGIBLE** | Must be verified disposable and free of active lock handles. | **None.** Temporary test and benchmark execution scratchpads. |
| `vault/cache/uv/wheels-v7/` | `UlvoOwnedShared` | **IMMUNE** | **IMMUNE** | Shared wheel cache used for rapid offline materialization. | **High.** Preserved to maintain offline reproducibility. |
| `vault/cache/uv/sdists-v10/` | `UlvoOwnedShared` | **IMMUNE** | **IMMUNE** | Source distributions cache. | **High.** Preserved to maintain offline reproducibility. |
| `vault/cache/uv/simple-v26/` | `UlvoOwnedShared` | **IMMUNE** | **IMMUNE** | PyPI index HTTP metadata and wheel hashes. | **Medium.** Preserved for rapid offline dependency resolution. |
| `vault/cache/uv/git-v1/` | `UlvoOwnedShared` | **IMMUNE** | **IMMUNE** | Cloned Git repositories for direct Git dependencies. | **High.** Preserved to maintain offline reproducibility. |
| `vault/cas/` | `UlvoOwnedShared` | **IMMUNE** | **IMMUNE** | Content-addressable payload store for deterministic toolchains. | **Critical.** Managed solely through explicit `ulvo cache gc`. |
| `vault/environments/` | `ActiveEnvironment` | **IMMUNE** | **IMMUNE** | Materialized project virtual environments. | **Strictly Immune.** Managed solely through project lifecycle retirement. |
| `vault/runtimes/rust/cargo/` | `ExternalPackageManager` | **IMMUNE** | **IMMUNE** | External toolchain package cache (Cargo/crates.io). | **Strictly Immune.** External package caches require dedicated tooling. |
| Workspace `target/` directories | `BuildIntermediate` | **IMMUNE** | **IMMUNE** | Intermediate Rust/C++ compilation artifacts. | **Governed Separately.** Handled by `ulvo storage build-prune`. |
| `config/logs/` | `LogsAndDiagnostics` | **IMMUNE** | **IMMUNE** | Structured execution receipts and audit event files. | **Retained & Rotated.** Managed automatically via LRU size budgets. |
| Vault snapshots & manifests | `RecoveryAndRollback` | **IMMUNE** | **IMMUNE** | Rollback receipts, transactional journals, and metadata. | **Permanent.** Never cleared by cache management. |
| Unrecognized vault paths | `Unknown` | **IMMUNE** | **IMMUNE** | Any path not recognized as a known disposable structure. | **Fail-Safe.** Never touched or enumerated for cleanup. |

---

## 3. The Single-Link vs Multi-Link Invariant Proof

A fundamental bug identified in legacy cache pruning was that it inspected only the first file in an `archive-v0` entry (`files.next()`). If a package folder contained multiple files where some were unshared while others were actively hardlinked to an environment, recursive removal would destroy the shared backing files.

`CacheGovernanceService` introduces a strict, non-negotiable validator:
```rust
// In CacheGovernanceService::is_candidate_disposable
for entry in WalkDir::new(dir) {
    let entry = entry?;
    if entry.file_type().is_file() {
        let meta = FsIdentity::query_handle(entry.path())?;
        if meta.link_count > 1 {
            // Actively hardlinked into at least one project environment!
            return Ok(false);
        }
    }
}
```
A directory candidate is **ONLY** disposable if **every single contained file** has an NTFS link count of exactly 1. If any file has `link_count > 1`, the entire directory is disqualified from automated cleanup.
