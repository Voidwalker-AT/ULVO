# Existing Capability Audit & Reuse Ledger

**Linage:** `codex/safe-cache-reclamation-audit-logging`  
**Commit:** `4a55fa7`  
**Date:** 2026-11-07  
**Status:** IMPLEMENTED & VERIFIED  

---

## 1. Architectural Mandate: Maximum Reuse & Zero Redundancy

In accordance with Section 1 of the mission guidelines:
> "Identify what is already implemented. Reuse existing services and data structures wherever practical. Do not create redundant logging, storage, or transaction frameworks."

The cache governance subsystem was engineered to build directly upon ULVO's existing mature primitives across `ulvo-core`, `ulvo-adapters`, `ulvo-discovery`, and `ulvo-services`.

---

## 2. Reused & Extended Capability Ledger

| Subsystem / Capability | Existing Source Location | Integration & Reuse Mode | Justification & Architectural Benefit |
| :--- | :--- | :--- | :--- |
| **Filesystem Identity & Hardlink Inspection** | `crates/ulvo-adapters/src/fs_identity.rs` | **Reused Directly** (`FsIdentity::query_handle`, `get_disk_free_bytes`) | Obtains Win32 `BY_HANDLE_FILE_INFORMATION` (`nFileIndexHigh`, `nFileIndexLow`, `nNumberOfLinks`, `volume_serial_number`). Reused existing disk space queries to determine true pre/post cleanup volume deltas. |
| **Diagnostic Logging & Event Journal** | `crates/ulvo-services/src/diagnostics.rs` | **Extended in Place** (`DiagnosticStore::record_command`) | Instead of creating a new logging framework, `DiagnosticStore` was extended with duration tracking, exit codes, and argument credential redaction. Preserves rotation budgets and lock safety. |
| **Vault Discovery & Path Anchoring** | `crates/ulvo-adapters/src/platform_config.rs` | **Reused Directly** (`PlatformConfig::load()`, `resolve_vault_path()`) | Uses established vault anchoring, environment variable overrides (`ULVO_VAULT_PATH`), and preferences file resolution without creating new configuration models. |
| **Project & Environment Discovery** | `crates/ulvo-discovery/src/project_lifecycle.rs` | **Reused Patterns** (`discover_managed_environments`) | Environment detection leverages existing scanning rules to identify active project venvs and ensure they are classified as `ActiveEnvironment` and shielded from cleanup. |
| **Safe Path Sanitization & Link Traversal Rejection** | `crates/ulvo-adapters/src/cas_storage.rs` | **Reused Invariants** (`canonicalize_and_check_boundary`) | Plan validation guarantees candidate paths reside strictly within authorized vault subdirectories and never follow symlinks/reparse points outside the root. |
| **CLI Dispatch & Error Handling** | `crates/ulvo-cli/src/main.rs` & `daily.rs` | **Extended in Place** | Integrated `CacheCommands` and `LogsCommands` directly into existing Clap hierarchy, reusing standard error formatters and inspection-command filters. |

---

## 3. Avoided Redundancies

1. **No Duplicate SQLite or Custom DB:** Plan and receipt storage utilizes lightweight atomic JSON files in `config/plans/` and `config/receipts/`, leveraging existing Serde models and avoiding heavyweight embedded databases.
2. **No Custom Process Runners:** Process quiescence checks and disk space calculations utilize standard Windows APIs via existing adapter bindings.
3. **No Divergent Logging Daemons:** All logging operates in-process via `DiagnosticStore`'s file-locked append mechanisms, adhering strictly to the Zero-Resident Daemon Invariant.
