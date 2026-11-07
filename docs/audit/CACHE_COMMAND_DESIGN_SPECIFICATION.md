# ULVO Cache Command Design & CLI Compatibility Specification

**Linage:** `codex/safe-cache-reclamation-audit-logging`  
**Commit:** `4a55fa7`  
**Date:** 2026-11-07  
**Status:** IMPLEMENTED & VERIFIED  

---

## 1. Executive Overview

This specification establishes the official CLI command interface, behavior contracts, and presentation ergonomics for ULVO's first-class cache management and audit logging system. The design strictly adheres to the principle of **Safe Cache Reclamation, Command Audit Logging & Storage Transparency**:

1. **Dry-Run by Default:** Inspection and cleanup planning (`ulvo cache clear`) are strictly non-mutating preview operations.
2. **Explicit Plan-Based Execution:** Destructive actions require a validated, reviewed, and non-expired plan ID (`ulvo cache clear --apply --plan <plan_id>`).
3. **Atomic Plan Revalidation:** Every candidate file's identity (`nFileIndexHigh/Low`), size, and hardlink count (`nNumberOfLinks == 1`) are re-queried via Win32 `BY_HANDLE_FILE_INFORMATION` immediately before deletion. Any drift results in conservative refusal.
4. **Structured Post-Operation Receipts:** Successful or partial cleanups emit a cryptographic `CleanupReceipt` recording deleted bytes, skipped files, reason codes, and verified filesystem free space delta.
5. **Command Audit Logging:** All invocations automatically record structured audit events into `DiagnosticStore` with argument redaction for sensitive credentials.

---

## 2. CLI Command Syntax & Behavior Matrix

| Command | Subcommand | Flags / Options | Execution Mode | Description & Guarantees |
| :--- | :--- | :--- | :--- | :--- |
| `ulvo cache` | Default | None | Read-only | Defaults to `ulvo cache ls`. Displays all cache stores, categories, and disposability. |
| `ulvo cache ls` | `ls` | `--json` | Read-only | Formatted tabular or pure JSON listing of all vault cache stores, capacities, and candidate counts. |
| `ulvo cache clear` | `clear` | None | Read-only (Dry Run) | Scans ULVO-owned disposable caches (`archive-v0`), computes savings, generates an expiring plan ID (30m), and presents an ANSI preview. |
| `ulvo cache clear` | `clear` | `--all` | Read-only (Dry Run) | Broadens disposable scan to include scratch directories. Does NOT touch active environments or shared package stores. |
| `ulvo cache clear` | `clear` | `--apply` (without `--plan`) | Blocked | Fails with exit code 1. Prevents accidental blind execution without explicit plan review. |
| `ulvo cache clear` | `clear` | `--apply --plan <id>` | Mutating (Revalidated) | Loads plan, verifies signature & expiration, revalidates file identities and hardlink count == 1, deletes eligible files, records receipt, and logs audit event. |
| `ulvo logs` | Root | `--json`, `--limit <N>` | Read-only | Lists historical operation logs, cleanup receipts, and CLI executions in tabular or JSON format. |
| `ulvo logs show` | `show` | `<operation-id>` | Read-only | Displays comprehensive JSON or formatted receipt / diagnostic event for the specified operation ID. |

---

## 3. Backward Compatibility Preservation

To ensure zero regressions across existing scripts, IDE integrations, and automated pipelines, all historical subcommands and aliases are fully preserved:

1. **`ulvo cache status`**: Maintained. Provides rapid summary of cache directories, sizes, and disposable file counts.
2. **`ulvo cache prune`**: Maintained. Retains legacy entrypoint while delegating to safe, single-link verified routines.
3. **`ulvo cache gc`**: Maintained. Retains garbage collection entrypoints for unreferenced content-addressable storage (CAS).
4. **`ulvo storage build-audit` & `ulvo storage build-prune`**: Maintained. Continues to govern workspace Cargo build directories and target artifacts.

---

## 4. Human Presentation & ANSI UX Standards

The presentation layer utilizes consistent terminal styling:
- **Headers & Titles:** Cyan bold headers (`=== ULVO Cache Cleanup Plan Preview: <id> ===`).
- **Safety Warnings:** Yellow warnings highlighting that the operation is a preview and no files have been modified.
- **Candidate Breakdown:** Formatted table detailing `Path`, `Resource Class`, `Physical Size`, and `Link Count`.
- **Actionable Execution Instructions:** Green terminal instructions providing the exact command line required to apply the plan:
  ```powershell
  To execute this cleanup plan, run:
    ulvo cache clear --apply --plan <id>
  ```
- **Execution Receipts:** Clear tabular separation between:
  - Total candidates evaluated.
  - Successfully deleted candidates & bytes.
  - Skipped resources & specific reason codes (e.g. `FileModifiedSincePlan`, `HardlinkDetected`, `FileLockedOrInUse`).
  - True physical free space reclaimed as verified by Windows `GetDiskFreeSpaceExW`.

---

## 5. Machine-Readable Schema Integrity (`--json`)

When `--json` is supplied, all human-readable decoration, ASCII banners, and conversational text are suppressed, outputting valid, unpolluted JSON adhering to stable Serde schemas:
- `ulvo cache ls --json` -> `CacheListReport`
- `ulvo cache clear --json` -> `CacheCleanupPlan`
- `ulvo cache clear --apply --plan <id> --json` -> `CleanupReceipt`
- `ulvo logs --json` -> `Vec<DiagnosticEventSummary>`
- `ulvo logs show <id> --json` -> `CleanupReceipt` or `DiagnosticEvent`
