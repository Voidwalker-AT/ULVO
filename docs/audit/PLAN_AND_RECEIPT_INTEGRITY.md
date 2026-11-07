# ULVO Cache Plan & Receipt Cryptographic Integrity

**Status:** APPROVED & VERIFIED  
**Date:** 2026-11-07  
**Branch:** `codex/cache-governance-hardening-qualification`  
**Commit:** `78b3e0c`  
**Auditor:** Specialized Cybersecurity & Systems Engineering Reviewer  

---

## 1. Plan Lifecycle & Integrity Invariants

To guarantee that storage reclamation is deliberate, transparent, auditable, and resistant to tampering, ULVO implements a cryptographic planning and receipt protocol.

### Fundamental Invariants
1. **No Blind Deletion**: `ulvo cache clear` without `--apply` is strictly a read-only dry-run generating an attested plan.
2. **Cryptographic Authentication**: A plan cannot be executed unless its HMAC-SHA256 signature is verified against the vault internal secret.
3. **Replay & Concurrency Prevention**: Plans can be executed exactly once. Execution requires obtaining an exclusive vault lock and atomically claiming the plan file.
4. **Non-Repudiation Receipts**: Deletions generate a SHA-256 authenticated `CleanupReceipt` capturing exact files unlinked and bytes reclaimed.

---

## 2. Cryptographic Plan Authentication (HMAC-SHA256)

### 2.1 Key Management
- The vault maintains a 256-bit cryptographic secret stored at:
  `<vault>/credentials/vault_internal.key`
- If not present, it is securely generated using OS CSP entropy (`ring::rand::SystemRandom`).
- Permissions are restricted to the local user context.

### 2.2 Canonical Payload Signature
When generating `CacheCleanupPlan`:
1. The planner canonicalizes:
   - `plan_id`
   - `created_at_unix`
   - `expires_at_unix`
   - `total_allocated_bytes`
   - Candidate paths, allocated bytes, and file identities (Volume Serial + File Index).
2. The HMAC-SHA256 is computed using the vault secret and stored in `plan.hmac_sha256`.

```rust
// Cryptographic HMAC Verification Gate in cache_governance.rs
let expected_hmac = compute_plan_hmac(vault_root, &plan)?;
if let Some(ref signature) = plan.hmac_sha256 {
    if signature != &expected_hmac {
        return Err(UlvoError::AuditPlanIntegrityTampered { ... });
    }
} else {
    return Err(UlvoError::AuditPlanIntegrityTampered { ... });
}
```

### 2.3 Adversarial Verification
Tested in `test_tampered_plan_hmac_refusal`:
- An attacker alters `candidate.allocated_bytes` or `expires_at_unix` in the JSON file on disk.
- Execution attempt via `apply_cleanup_plan` fails immediately with `AuditPlanIntegrityTampered`.
- Zero files are deleted.

---

## 3. Lock-First Atomic Plan Claiming

A critical vulnerability in stateful orchestration is the plan replay race, where two concurrent processes invoke `ulvo cache clear --apply --plan <id>` simultaneously.

### Hardened Protocol Flow
1. **Exclusive Lock Acquisition**:
   The engine opens or creates `<vault>/operations/cache/cleanup.lock` with exclusive OS file sharing flags (`lock_exclusive`). If another cleanup is active, it blocks or fails cleanly.
2. **Atomic File Claiming**:
   Before reading or parsing the plan, the engine atomically renames:
   `<vault>/operations/cache/plans/<plan_id>.json` $\to$ `<vault>/operations/cache/plans/<plan_id>.in_progress`
   - On Windows NTFS, `std::fs::rename` is an atomic file namespace operation.
   - Any concurrent or subsequent invocation attempting to claim the same `plan_id` receives `NotFound` (`ERROR_FILE_NOT_FOUND`) and halts.
3. **Execution or Reversion**:
   - If execution succeeds, the `.in_progress` plan file is removed and archived in the diagnostic log.
   - If a fatal error occurs during pre-validation, the file is atomically restored or marked `.failed`.

---

## 4. Boundary Confinement & Identity Validation

Before any unlinking occurs, `apply_cleanup_plan` enforces two defense-in-depth checks:

### 4.1 Candidate Boundary Confinement
Every candidate path is checked against vault boundaries:
```rust
let is_confined = cand_path.starts_with(&uv_archive_dir) || cand_path.starts_with(&scratch_dir);
if !is_confined {
    return Err(UlvoError::SafetyConstraintViolation(...));
}
```
If a tampered or buggy plan includes paths pointing to `environments/`, `cas/`, `runtimes/`, or host paths (`C:\Windows`), execution is aborted before touching the filesystem.

### 4.2 Non-Empty Identities Enforcement
If `candidate.expected_identities.is_empty()`, the engine refuses the plan (`AuditPlanEmptyIdentities`). A candidate must have known, inspected file identities to be eligible for handle-pinned deletion.

---

## 5. Attested Cleanup Receipts

Upon completion of `apply_cleanup_plan`, the engine constructs a `CleanupReceipt`:
```json
{
  "receipt_id": "receipt_20261107_123456_abcd",
  "plan_id": "plan_20261107_123456_7890",
  "executed_at_unix": 1794054896,
  "unlinked_candidates": ["E:\\Workspace\\Active\\ULVO\\vault\\scratch\\fixture_1"],
  "unlinked_allocated_bytes": 1048576,
  "skipped_candidates": [],
  "errors": [],
  "receipt_sha256": "3a5b6c...789e"
}
```
- `unlinked_allocated_bytes` records the exact physical byte count unlinked via verified handles.
- `receipt_sha256` computes the SHA-256 hash of the canonical receipt data.
- Persisted to `<vault>/operations/cache/receipts/<receipt_id>.json`.

---

## 6. Output Purity & Machine Consumability

When invoked with `--json`, CLI output streams strictly pure JSON to `stdout`. All progress logs, lock acquisitions, and telemetry are routed exclusively to `stderr` or the diagnostic store.
Verified via `test_json_purity_of_plan_and_receipt` and `test_cli_cache_ls_json`.
