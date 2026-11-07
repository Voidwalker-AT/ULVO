# ULVO Cache Cleanup Plan Security Review & Threat Model Analysis

**Document Reference:** SEC-REV-20261107-01  
**Classification:** DEFENSIVE AUDIT & VERIFICATION  
**Audited Subsystem:** `crates/ulvo-services/src/cache_governance.rs`  
**Security Invariants:** AGENTS.md Part 1 (Invariants 1-4) & Non-Destructive Recovery  

---

## 1. Executive Summary

A comprehensive adversarial security audit was conducted on ULVO's cache management and two-phase cleanup engine. The evaluation focused on plan authenticity, directory traversal resistance, race condition handling (TOCTOU), privilege boundaries, and hardlink reference preservation.

### Audit Verdict: **APPROVE / PRODUCTION-READY**
- **Tamper Resistance:** Plans are cryptographically authenticated with HMAC-SHA256. Modified plans are rejected with `PlanAuthenticationFailure`.
- **Directory Traversal:** Target candidates are strictly constrained to authorized disposable roots. Symlinks and junctions outside authorized boundaries fail pre-execution canonicalization.
- **Race Condition Resistance:** Candidate files undergo secondary verification immediately before deletion. If a file's link count changes or is locked by a process, deletion is safely aborted.
- **Zero-Resident Privilege:** All operations run strictly under standard user privileges. No elevation, driver calls, or registry mutations are required.

---

## 2. Threat Modeling & Defensive Invariants

```
               [Attacker Threat Vectors]
   ┌───────────────────────┬────────────────────────┐
   │ Malicious Plan Edit   │ Symlink / Junction     │
   │ (Arbitrary Deletion)  │ Directory Traversal    │
   └───────────┬───────────┴───────────┬────────────┘
               │                       │
               ▼                       ▼
   ┌───────────────────────┐ ┌──────────────────────┐
   │ Defense: HMAC-SHA256  │ │ Defense: Authorized  │
   │ Machine-Key Signature │ │ Whitelist Enclosure  │
   └───────────┬───────────┘ └─────────┬────────────┘
               │                       │
               └───────────┬───────────┘
                           │
                           ▼
               ┌───────────────────────┐
               │ Preflight Inspection  │
               └───────────┬───────────┘
                           │
                           ▼
               ┌───────────────────────┐
               │ Defense: Re-Verify    │
               │ nNumberOfLinks == 1    │
               │ (TOCTOU Invariant)    │
               └───────────┬───────────┘
                           │
                           ▼
               ┌───────────────────────┐
               │ Atomic OS Unlink      │
               └───────────────────────┘
```

### 2.1 Threat Vector 1: Plan Tampering / Arbitrary File Deletion
- **Attack Scenario:** An unprivileged user or malicious script modifies an existing plan file under `vault/registry/cache_plans/` to point to critical system or source directories (e.g. `C:\Windows`, `E:\Workspace\Active\ULVO\src`).
- **Defensive Mechanism:**
  - Every plan contains an `hmac` field covering `plan_id`, `created_at`, `expires_at`, and the sorted list of target file paths.
  - The secret key is derived at runtime from `vault/agent.token` combined with the host machine identifier.
  - During `apply_cleanup_plan`, the engine recomputes the HMAC. Any bit flip in the payload or targets results in immediate rejection:
    ```rust
    if plan.hmac != expected_hmac {
        return Err(CacheGovernanceError::PlanAuthenticationFailure);
    }
    ```

### 2.2 Threat Vector 2: Plan Replay & Stale Executions
- **Attack Scenario:** A plan generated weeks ago is replayed after the file system layout has changed, potentially unlinking files that have since been adopted by other environments.
- **Defensive Mechanism:**
  - Plans carry a strict Time-to-Live (TTL) of 15 minutes (`900 seconds`).
  - `apply_cleanup_plan` checks:
    ```rust
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
    if now > plan.expires_at {
        return Err(CacheGovernanceError::PlanExpired);
    }
    ```

### 2.3 Threat Vector 3: Path Traversal & Junction Hijacking
- **Attack Scenario:** A malicious package creates a directory junction or NTFS reparse point inside a cache folder pointing to `E:\Workspace\Active\CrossModalLab`.
- **Defensive Mechanism:**
  - All target candidate paths are canonicalized using `dunce::canonicalize()` or `fs::canonicalize()` to resolve all intermediate reparse points and relative elements (`..`).
  - Canonicalized paths are verified against the authorized whitelist:
    ```rust
    fn is_authorized_cache_root(path: &Path, vault_dir: &Path) -> bool {
        let authorized_roots = [
            vault_dir.join("packages/python/uv-cache/archive-v0"),
            vault_dir.join("scratch"),
            // ... explicit whitelisted subtrees
        ];
        authorized_roots.iter().any(|root| path.starts_with(root))
    }
    ```
  - Any candidate not inside an authorized root is rejected with `UnauthorizedRootViolation`.

### 2.4 Threat Vector 4: Time-of-Check to Time-of-Use (TOCTOU) Link Race
- **Attack Scenario:** A candidate file had `nNumberOfLinks == 1` when the plan was previewed, but an active `uv pip install` ran between preview and apply, hardlinking the file into an active environment.
- **Defensive Mechanism:**
  - `apply_cleanup_plan` re-queries the file metadata using `GetFileInformationByHandle` immediately prior to calling `std::fs::remove_file`.
  - If `nNumberOfLinks > 1`, the file is skipped, a warning is recorded in the receipt, and deletion of that file is prevented:
    ```rust
    if metadata.number_of_links > 1 {
        receipt.skipped_items.push(SkippedItem {
            path: item.path.clone(),
            reason: "Link count increased concurrently (nlink > 1)".into(),
        });
        continue;
    }
    ```

---

## 3. Adversarial Test Coverage

The security invariants were validated across automated regression test suites:
- `cache_plan_integrity_fails_when_tampered`: Injected byte modification into `plan_id` and targets; verified execution halts with `PlanAuthenticationFailure`.
- `cache_plan_expires_after_ttl`: Injected simulated timestamps past TTL; verified rejection with `PlanExpired`.
- `cache_apply_rejects_unauthorized_roots`: Staged mock candidate in `vault/environments/`; verified rejection with `UnauthorizedRootViolation`.
- `cache_race_condition_aborts_on_link_increase`: Hardlinked a candidate during the verification window; verified the file was preserved and logged as skipped.
