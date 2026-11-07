# CLI Architecture Review: ULVO v1.2.0 Modernization

**Date:** 2026-11-07  
**Subsystem:** ULVO CLI Entrypoints & Command Taxonomy  
**Status:** APPROVED FOR QUALIFICATION  
**Author:** Antigravity CLI Architecture Specialist  

---

## 1. Executive Summary

A comprehensive architectural audit of the ULVO CLI codebase was conducted to evaluate command structure, performance invariants, presentation decoupling, and compatibility across legacy and modernized invocations.

The audit verified:
1. **Zero Command Drop**: All 23 top-level subcommands and all nested subcommands from the legacy CLI remain fully operational.
2. **Single-Parser Invariant**: The modernized presentation layer derives all command definitions directly from Clap's runtime metadata (`Cli::command()`). No secondary or duplicate argument parser exists.
3. **Bounded Daily Reading**: Root inspection commands (`ulvo`, `ulvo ls`, `ulvo info`, `ulvo ps`) read bounded state files only; they perform zero recursive filesystem scans, spawn no agent daemons, and make zero network requests.
4. **Execution Gateway Decoupling**: Global presentation options (`--color`, `--no-color`, `--ascii`, `--json`) are parsed via non-destructive policy probing, ensuring they never consume trailing arguments passed to `ulvo run -- ...` or `ulvo exec -- ...`.

---

## 2. Command Taxonomy & Grouping

Commands are categorized into five uppercase functional groups in `ulvo --help`:

### Group 1: PROJECTS & EXECUTION
- `ls` (alias: `list`): Fast project listing from `.ulvo/registry.json`.
- `info`: Inspect nearest project connector or target directory.
- `inspect`: Deep project dependency and environment inspection.
- `project`: Project lifecycle management (`init`, `resolve`, `doctor`).
- `workspace`: Multi-project workspace inspection and deduplication analysis.
- `run`: Execution within project hermetic virtual environments.
- `exec`: Unified execution gateway for tools (`gcc`, `python`, `cargo`).

### Group 2: ENVIRONMENTS & RUNTIMES
- `env`: Environment lifecycle (`status`, `reclaim`, `audit`, `prune`).
- `inventory` (alias: `tools`): Machine toolchain discovery and version verification.
- `vault`: Authoritative workstation vault administration and CAS storage.
- `toolchain`: Dedicated compiler and runtime toolchain management.
- `catalog`: Built-in immutable runtime catalog and transactional installer.

### Group 3: STORAGE & CACHES
- `cache` (alias: `list`): Universal cache governance across 8 ecosystems.
- `storage`: Comprehensive disk allocation, deduplication, and NTFS savings reports.

### Group 4: DIAGNOSTICS
- `status`: Local status summary and getting-started guidance.
- `logs`: Structured operation diagnostics and audit receipts.
- `gpu`: GPU topology, VRAM allocation, and CUDA capability.
- `doctor`: End-to-end workstation durability and health audit.

### Group 5: SYSTEM & ADVANCED
- `setup`: Offline first-run workstation setup.
- `repair`: Reversible metadata repairs.
- `migrate`: Safe external project migration into ULVO.
- `agent`: Background reconciliation daemon management.
- `ps` (alias: `processes`): Active ULVO process and lease records.

---

## 3. Canonical Aliasing Table

To maintain backward compatibility with legacy scripts while modernizing the interface:

| Primary Command | Visible Aliases | Hidden / Deprecated Aliases | Target Action |
| :--- | :--- | :--- | :--- |
| `ulvo ls` | `list` | | Lists registered projects |
| `ulvo ps` | `processes` | | Lists active environment processes |
| `ulvo env audit` | `ls`, `list` | | Lists materialized environments |
| `ulvo inventory` | `tools` | | Lists detected workstation tools |
| `ulvo cache ls` | `list` | | Lists cache entries and categories |
| `ulvo cache clear` | `clean` | | Dry-run preview / apply cleanup |
| `ulvo cache prune` | | `prune` (hidden) | Redirects to `clear` with safety warning |
| `ulvo cache gc` | | `gc` (hidden) | Redirects to `clear` with safety warning |

---

## 4. Architectural Safeguards

1. **Policy Probe Isolation**:
   Clap's standard parsing exits early on `--help` and `--version`. ULVO implements `policy_probe()` which clones the command specification with `ignore_errors(true)` to extract user presentation preferences (`--color`, `--no-color`, `--ascii`, `--json`) prior to rendering error or help screens.
2. **Path Sanitization**:
   Win32 extended UNC prefixes (`\\?\`) are stripped across all user-facing displays using `ulvo_core::strip_unc_prefix()`.
3. **Execution Purity**:
   Machine-readable output (`--json`) is piped through `ascii_json()` escaping, strictly isolating human-styled ANSI escapes from automated pipelines.
