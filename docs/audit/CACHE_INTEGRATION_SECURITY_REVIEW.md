# Cache Integration Security Review: ULVO v1.2.0

**Audit Date:** 2026-11-07  
**Subsystem:** Universal Cache Governance, Cleanup Protocols & Cryptographic Safeguards  
**Status:** PASSED (Fail-Closed Guarantees Verified)  

---

## 1. Security Architecture & Threat Model

ULVO manages workstation-wide development caches across 8 ecosystems. Caches frequently contain shared objects, compiled binaries, and hardlinked runtime assets. Unchecked deletion poses severe risks of runtime failure, data corruption, and offline breakage.

### Core Security Invariants:
1. **Zero Autonomous Deletion**: The default invocation of `ulvo cache clear` is strictly a read-only preview. It cannot delete, move, or modify any file on disk without an explicit `--apply --plan <ID>` directive.
2. **Cryptographic HMAC-SHA256 Authorization**: Every cleanup plan is signed with an HMAC-SHA256 digest keyed with a vault secret. Tampered plan files or synthetic candidate lists are rejected fail-closed.
3. **Plan Expiration & Monotonicity**: Plans carry an absolute ISO-8601 creation timestamp and expire after 15 minutes to prevent replay attacks or stale state applications.
4. **TOCTOU Elimination via Handle-Verified Deletion**: During `--apply`, every file candidate is opened with `FILE_FLAG_BACKUP_SEMANTICS` and `FILE_SHARE_DELETE`. ULVO queries `BY_HANDLE_FILE_INFORMATION` to verify that `nVolumeSerialNumber`, `nFileIndexHigh`, `nFileIndexLow`, and `nNumberOfLinks` match the reviewed plan. If a file was replaced with a symlink, edited, or hardlinked by an active project, deletion is aborted immediately.
5. **Fail-Closed Reparse Point Rejection**: Reparse points, NTFS directory junctions, and POSIX symlinks are strictly rejected from cleanup traversals via `reject_links()`.
6. **Immutable Shared Storage Isolation**: Shared packages (`vault/packages/python/shared`) and content-addressed stores (`vault/packages/cas`) are classified as `UlvoOwnedShared` and are permanently exempt from cache clear candidates.

---

## 2. Hardened Legacy Command Defenses

The CLI previously exposed `ulvo cache prune` and `ulvo cache gc` which performed naive directory unlinking. These entrypoints have been hardened:

```rust
CacheCommands::Prune { dry_run } => {
    if !dry_run {
        ui::error("Direct unreviewed cache pruning is disabled for safety. Use 'ulvo cache clear' to generate a reviewed cryptographic cleanup plan, then execute with 'ulvo cache clear --apply --plan <plan_id>'.");
        return Ok(1);
    }
    ...
}
```

- Any attempt to run unreviewed pruning without `--dry-run` fails closed with exit code 1.
- Both commands are marked `#[command(hide = true)]` to deprecate their usage in favor of `ulvo cache clear`.

---

## 3. Adversarial Test Evidence

The cache security engine was verified against 17 dedicated adversarial unit and integration tests (`crates/ulvo-services/tests/cache_governance_tests.rs`):

| Test Identifier | Adversarial Vector | Expected Behavior | Observed Result |
| :--- | :--- | :--- | :--- |
| `test_active_and_shared_hardlink_cache_is_excluded` | NTFS hardlink between cache and venv | Excluded from cleanup plan | **PASS** |
| `test_tampered_plan_hmac_refusal` | Forged candidate entry in plan JSON | HMAC mismatch -> Refusal | **PASS** |
| `test_stale_expired_plan_refusal` | Plan timestamp > 15 minutes old | Expiration check -> Refusal | **PASS** |
| `test_out_of_bounds_candidate_path_refusal` | Path traversal (`..\..\vault\runtimes`) | Canonical boundary check -> Refusal | **PASS** |
| `test_changed_file_identity_refusal` | File replaced with hardlink/different inode | Handle verification mismatch -> Refusal | **PASS** |
| `test_unreviewed_file_in_directory_prevents_deletion` | Unreviewed file dropped into candidate dir | Directory removal blocked fail-closed | **PASS** |
| `test_locked_file_partial_cleanup` | Candidate held open by another process | Partial cleanup logged; receipts retained | **PASS** |
| `test_positional_credential_and_url_auth_redaction` | URL credentials in command args | Passwords redacted from logs | **PASS** |

All 17 tests passed with zero failures.
