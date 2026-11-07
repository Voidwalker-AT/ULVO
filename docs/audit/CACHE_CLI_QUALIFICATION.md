# ULVO Universal Cache CLI Architecture & Qualification Report

**Document ID:** `REP-CACHE-CLI-QUAL-20261108`  
**Repository:** `E:\Workspace\Active\ULVO`  
**Crates Tested:** `crates/ulvo-cli`, `crates/ulvo-core`, `crates/ulvo-services`  
**Date:** 2026-11-08  
**Status:** QUALIFIED & VERIFIED  

---

## 1. Executive Summary

As development workstations adopt polyglot tech stacks, development caches across Python (uv/pip), Rust (cargo), Node.js (npm), C/C++ (MSYS2/pacman), Java (Maven/Gradle), Ruby (gem), Go, and .NET (NuGet) operate in complete isolation. Without unified coordination, these caches redundantly download identical upstream packages, leave obsolete build artifacts unpruned, and consume tens of gigabytes of unique physical disk space.

ULVO's **Universal Cache CLI** bridges this gap. It provides a single, unified, and color-coded command-line interface that discovers, classifies, monitors, and safely prunes development caches across all supported ecosystems while respecting the native resolution authority of each individual package manager.

Crucially, the CLI strictly adheres to a **preview-by-default, two-phase commit** safety model: no files are ever deleted without an explicit, cryptographically verifiable cleanup plan ID (`plan_cache_...`).

---

## 2. Command Surface & Architecture

The cache management command tree is exposed under the top-level `ulvo cache` namespace:

```text
ulvo cache [COMMAND]

COMMANDS:
    ls, list       List cache entries, allocations, and classifications (default)
    status         Show exact physical allocation per package manager (uv, cargo, npm, etc.)
    clear, clean   Plan or apply safe cache cleanup (preview dry-run by default)
    history        View historical cache cleanup receipts and audit log
```

### 2.1 Default Inspection: `ulvo cache ls`
When invoked with no arguments or with `ls`, the CLI displays an ANSI-formatted inventory table detailing every detected cache store, its classification (`PackageCache`, `BuildArtifact`, `DiagnosticArchive`), total files, physical bytes, logical bytes, and disposable status:

```text
ULVO Cache Inventory & Governance
Vault Root: E:\Workspace\Active\ULVO\vault
Total Physical Storage: 12,897,419,264 bytes (12,299.98 MB, 12.01 GB)
Total Disposable Storage: 1,489,120,256 bytes (1,419.99 MB)

┌──────────────────────────────────────┬──────────────────┬────────┬───────────┬───────────┬────────────┐
│ Cache Entry                          │ Classification   │ Files  │ Physical  │ Logical   │ Disposable │
├──────────────────────────────────────┼──────────────────┼────────┼───────────┼───────────┼────────────┤
│ packages/python/uv-cache/archive-v0  │ PackageCache     │ 1,240  │ 612.40 MB │ 612.40 MB │ YES        │
│ packages/python/uv-cache/wheels      │ PackageCache     │ 8,920  │ 4,120.5 MB│ 4,120.5 MB│ NO         │
│ runtimes/rust/cargo/registry/cache   │ PackageCache     │ 3,110  │ 876.50 MB │ 876.50 MB │ YES        │
│ target/debug/incremental             │ BuildArtifact    │ 4,500  │ 720.00 MB │ 720.00 MB │ YES        │
└──────────────────────────────────────┴──────────────────┴────────┴───────────┴───────────┴────────────┘
```

When invoked with `--json`, the command emits schema version 1 structured JSON:
```json
{
  "schema_version": 1,
  "vault_root": "E:\\Workspace\\Active\\ULVO\\vault",
  "total_physical_bytes": 12897419264,
  "disposable_physical_bytes": 1489120256,
  "entries": [ ... ]
}
```

### 2.2 Ecosystem Breakdown: `ulvo cache status`
Provides a high-level summary grouped by ecosystem runtime, distinguishing authoritative package stores from intermediate compilation caches.

### 2.3 Two-Phase Safe Pruning: `ulvo cache clear`
The `clear` (alias `clean`) command enforces a strict two-phase workflow:

1. **Phase 1: Non-Destructive Preview (Default)**
   - Running `ulvo cache clear` (or with filters like `--python`, `--rust`, `--all`) scans the targeted stores, computes candidate sizes, and generates an ephemeral, cryptographically distinct Plan ID (e.g. `plan_cache_20261108_9f2a7c`).
   - **Zero files are deleted.** The CLI outputs an exact preview table and instructs the operator on how to apply the plan.
   - If `--apply` is passed without a plan ID (`ulvo cache clear --apply`), the CLI **immediately rejects the invocation with exit code 1**:
     ```text
     Error: --apply requires a valid, reviewed plan ID via --plan <plan_id>.
     Run 'ulvo cache clear' first to generate and review a cleanup plan.
     ```

2. **Phase 2: Transactional Execution (`--apply --plan <plan_id>`)**
   - The operator applies the reviewed plan via `ulvo cache clear --apply --plan plan_cache_20261108_9f2a7c`.
   - The engine validates plan freshness and integrity, verifies process quiescence (ensuring no compiler or package manager processes are running), and performs surgical file removal.
   - Upon completion, the engine logs an immutable operation receipt to `vault/metadata/audit_log.sqlite` and emits a structured completion receipt containing `operation_id`, `resources_removed`, `actual_physical_bytes_reclaimed`, and `exit_status: "SUCCESS"`.

### 2.4 Multi-Ecosystem Targeting Matrix
The CLI provides dedicated ecosystem filter flags and a generic `--ecosystem <name>` parameter:
- `--python`: Targets unreferenced uv wheel archives and pip http caches.
- `--rust`: Targets `.crate` download archives and intermediate `incremental/` compiler directories.
- `--node`: Targets unindexed npm `_cacache` content and npx binary shims.
- `--java`: Targets transient Maven / Gradle wrapper downloads.
- `--ruby`: Targets superseded `.gem` packages.
- `--go`: Targets detached module cache archives (`go/pkg/mod/cache/download`).
- `--cpp`: Targets cached MSYS2 pacman package tarballs.
- `--dotnet`: Targets transient NuGet fallback caches.
- `--all`: Evaluates all registered ecosystems against safe disposal criteria.

---

## 3. Acceptance Testing & Invariant Qualification

Acceptance tests for the cache CLI are implemented in Rust within [`crates/ulvo-cli/tests/cache_cli_acceptance.rs`](file:///E:/Workspace/Active/ULVO/crates/ulvo-cli/tests/cache_cli_acceptance.rs).

### 3.1 Test Coverage & Scenarios

| Test Identifier | Acceptance Criteria Tested | Result |
| :--- | :--- | :--- |
| `test_cli_cache_defaults_to_ls` | Executing bare `ulvo cache` routes to inventory listing; returns exit code 0; contains human-readable header. | **PASS** |
| `test_cli_cache_ls_json` | Executing `ulvo cache ls --json` outputs schema-compliant JSON with `schema_version == 1` and populated `entries` array. | **PASS** |
| `test_cli_cache_clear_dry_run_and_apply_flow` | 1. `clear --json` creates valid `plan_cache_*` without deleting files.<br>2. `clear --apply` without `--plan` fails with exit code 1.<br>3. `clear --all --apply` without `--plan` fails with exit code 1.<br>4. `clear --apply --plan <id>` executes removal and outputs receipt.<br>5. `ulvo logs show <op_id>` retrieves exact recorded operation.<br>6. Candidate files removed, authoritative environment untouched. | **PASS** |
| `test_cli_cache_clear_human_presentation` | Verifies colored ANSI layout, clear distinction between preview and mutation, and warning banners in terminal output. | **PASS** |
| `test_cli_cache_history` | Verifies operation history ledger records operations chronologically, displays operation IDs, and formats duration in ms. | **PASS** |
| `test_cli_cache_clear_ecosystem_flags` | Verifies individual ecosystem flags (`--python`, `--rust`, `--node`, `--cpp`, `--ruby`, `--java`, `--go`, `--dotnet`, `--all`, `--ecosystem python`) correctly filter candidate discovery. | **PASS** |

### 3.2 Safety Invariants Grounded in Code

1. **Plan Expiration & Validation:** A plan cannot be applied if more than 30 minutes have elapsed or if directory state has drifted.
2. **Transactional Logging:** Every executed operation writes an immutable record into the SQLite audit store with microsecond timestamps and user identity.
3. **Hardlink Inviolability:** Cache cleanup routines verify that targets to be removed are not hardlinked into active virtual environments (`vault/environments/`).

---

## 4. Operational Sign-Off

The ULVO Cache CLI successfully provides unified multi-language cache governance, eliminates uncoordinated disk waste, and guarantees that no destructive deletion can occur without human review and explicit plan authorization.
