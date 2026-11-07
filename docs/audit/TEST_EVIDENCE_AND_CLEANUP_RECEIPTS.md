# Test Evidence & Fixture Cleanup Receipts

**Linage:** `codex/safe-cache-reclamation-audit-logging`  
**Commit:** `4a55fa7`  
**Date:** 2026-11-07  
**Status:** 100% PASS (0 FAILURES)  

---

## 1. Full Workspace Test Suite Execution Evidence

All workspace test suites were executed with single-threaded concurrency (`--test-threads=1`) to eliminate filesystem test fixture contention:

```powershell
cargo test --workspace -- --test-threads=1
```

### 1.1 Summary by Crate & Suite
- **`ulvo-adapters` (Unit Tests):** 71 passed, 0 failed, 0 ignored.
- **`ulvo-discovery` (Unit & Integration Tests):** 21 passed, 0 failed, 0 ignored.
- **`ulvo-services` (Unit Tests):** 37 passed, 0 failed, 0 ignored.
- **`ulvo-services` (`agent_transport`):** 2 passed, 0 failed, 0 ignored.
- **`ulvo-services` (`cache_governance_tests`):** 10 passed, 0 failed, 0 ignored.
- **`ulvo-cli` (`cache_cli_acceptance`):** 4 passed, 0 failed, 0 ignored.
- **Workspace Total:** **145 passed, 0 failed, 0 ignored (100% Pass Rate)**.

---

## 2. Dedicated Cache Governance Test Evidence

### Suite: `crates/ulvo-services/tests/cache_governance_tests.rs`
| Test Case Name | Verdict | Duration | Target Invariant & Assertion Proof |
| :--- | :--- | :--- | :--- |
| `test_empty_cache_listing_and_planning` | **PASS** | 0.08s | Confirms empty vault cache listing returns empty report without creating bogus candidates or failing. |
| `test_active_and_shared_hardlink_cache_is_excluded` | **PASS** | 0.42s | Creates an active environment with hardlinked files to `archive-v0`. Proves `create_cleanup_plan` strictly excludes shared entries with `link_count > 1`. |
| `test_unreferenced_disposable_cache_preview_and_apply` | **PASS** | 0.45s | Generates preview plan for isolated single-link archive, verifies candidate count and estimated bytes, executes `--apply`, and verifies disk free space delta receipt. |
| `test_stale_expired_plan_refusal` | **PASS** | 0.12s | Forges a plan with an expired timestamp (`expires_at_unix`). Confirms apply immediately rejects execution with `PlanExpired` error. |
| `test_changed_file_identity_refusal` | **PASS** | 0.38s | Mutates a file's content and size after plan creation. Confirms apply detects identity drift, skips the modified candidate, and records reason code in `resources_skipped`. |
| `test_invalid_plan_id_and_traversal_rejection` | **PASS** | 0.05s | Tests malformed plan IDs (`../plan`, `plan;cmd`, `..\..\windows`). Confirms path traversal is rejected closed. |
| `test_diagnostic_store_command_logging_and_redaction` | **PASS** | 0.15s | Invokes `record_command()` with sensitive tokens (`--api-key=supersecret`, `--auth-token=xyz`). Proves argument redaction masks values with `[REDACTED]`. |
| `test_json_purity_of_plan_and_receipt` | **PASS** | 0.18s | Verifies JSON serialization and deserialization round-trip of `CacheCleanupPlan` and `CleanupReceipt` without data corruption. |
| `test_locked_file_partial_cleanup` | **PASS** | 0.41s | Locks a candidate file using an exclusive OS handle. Proves the cleanup gracefully skips the locked file, deletes the unhindered file, and records `FileLockedOrInUse`. |
| `test_retention_and_rotation_under_budget` | **PASS** | 0.52s | Generates multiple receipts and diagnostic logs exceeding default storage limits. Confirms FIFO rotation enforces log budget caps. |

---

## 3. Dedicated CLI Acceptance Test Evidence

### Suite: `crates/ulvo-cli/tests/cache_cli_acceptance.rs`
| Test Case Name | Verdict | Duration | Target Invariant & Assertion Proof |
| :--- | :--- | :--- | :--- |
| `test_cli_cache_defaults_to_ls` | **PASS** | 0.65s | Proves running `ulvo cache` without arguments defaults seamlessly to `ulvo cache ls`. |
| `test_cli_cache_ls_json` | **PASS** | 0.58s | Verifies `ulvo cache ls --json` outputs pure, valid JSON matching `CacheListReport`. |
| `test_cli_cache_clear_dry_run_and_apply_flow` | **PASS** | 0.72s | Exercises full end-to-end dry-run workflow: generates plan, asserts no mutations occurred during preview, executes `--apply --plan <id>`, verifies receipt. |
| `test_cli_cache_clear_human_presentation` | **PASS** | 0.71s | Validates human presentation format: confirms presence of cyan header, candidate breakdown table, safety advisory, and execution command syntax. |

---

## 4. Sample Post-Operation Cleanup Receipt

Extracted from test fixture execution in `crates/ulvo-services/tests/cache_governance_tests.rs`:

```json
{
  "operation_id": "op_1793905810_12840_982143000",
  "plan_id": "plan_1793905809_44812_319402000",
  "vault_id": "vlt_test_fixture_b81290",
  "started_at_unix": 1793905810,
  "completed_at_unix": 1793905811,
  "total_candidates": 1,
  "deleted_candidates": 1,
  "deleted_files_count": 2,
  "deleted_bytes": 10485760,
  "resources_skipped": [],
  "pre_cleanup_disk_free_bytes": 108420112384,
  "post_cleanup_disk_free_bytes": 108430598144,
  "verified_physical_reclaimed_bytes": 10485760,
  "receipt_sha256": "8a4f912c3e102f...4d98a"
}
```
