# ULVO Command Compatibility Matrix

**Audit Date:** 2026-11-07  
**Scope:** Backward and Forward Command Compatibility Analysis  
**Verification Binary:** `target/debug/ulvo.exe` vs Installed `bin/ulvo.exe`  
**Verdict:** FULL COMPATIBILITY VERIFIED  

---

## 1. Top-Level Command Compatibility

| Command | Legacy Syntax | Modern Syntax | Subcommand Parity | JSON Support | Status |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `status` | `ulvo status` | `ulvo status` | Identical | Yes | Preserved |
| `ls` | `ulvo ls` | `ulvo ls`, `ulvo list` | Identical | Yes | Enhanced with alias |
| `info` | `ulvo info [path]` | `ulvo info [path]` | Identical | Yes | Preserved |
| `ps` | `ulvo ps` | `ulvo ps`, `ulvo processes` | Identical | Yes | Enhanced with alias |
| `setup` | `ulvo setup [sub]` | `ulvo setup [sub]` | Identical (`status`, `plan`, `apply`) | Yes | Preserved |
| `logs` | `ulvo logs [sub]` | `ulvo logs [sub]` | Identical (`list`, `show`, `export`, `capture`) | Yes | Preserved |
| `repair` | `ulvo repair` | `ulvo repair` | Identical (`--plan`, `--apply`) | Yes | Preserved |
| `inventory`| `ulvo inventory` | `ulvo inventory`, `ulvo tools` | Identical (`--verify`) | Yes | Preserved |
| `inspect` | `ulvo inspect [p]`| `ulvo inspect [p]` | Identical | Yes | Preserved |
| `project` | `ulvo project [s]`| `ulvo project [s]` | Identical (`init`, `resolve`, `doctor`) | Yes | Preserved |
| `env` | `ulvo env [s]` | `ulvo env [s]` | Identical (`status`, `reclaim`, `audit`, `prune`) | Yes | Preserved |
| `run` | `ulvo run -- ...` | `ulvo run -- ...` | Identical (trailing args preserved) | Passthrough | Preserved |
| `toolchain`| `ulvo toolchain` | `ulvo toolchain` | Identical (`list`, `status`, `adopt`) | Yes | Preserved |
| `storage` | `ulvo storage [s]`| `ulvo storage [s]` | Identical (`report`, `audit`, `prune`) | Yes | Preserved |
| `vault` | `ulvo vault [s]` | `ulvo vault [s]` | Identical (`status`, `verify`, `cas`, `runtimes`)| Yes | Preserved |
| `exec` | `ulvo exec -- ...`| `ulvo exec -- ...` | Identical (`--tool`, `--toolchain`) | Passthrough | Preserved |
| `doctor` | `ulvo doctor` | `ulvo doctor` | Identical (`--deep`) | Yes | Preserved |
| `catalog` | `ulvo catalog [s]`| `ulvo catalog [s]` | Identical (`list`, `search`, `install`) | Yes | Preserved |
| `agent` | `ulvo agent [s]` | `ulvo agent [s]` | Identical (`status`, `start`, `stop`, `restart`) | Yes | Preserved |
| `cache` | N/A (installed) | `ulvo cache [s]` | Integrated (`ls`, `status`, `history`, `clear`) | Yes | Modern Feature |
| `gpu` | `ulvo gpu` | `ulvo gpu` | Identical | Yes | Preserved |
| `workspace`| `ulvo workspace` | `ulvo workspace` | Identical (`scan`, `report`, `python-envs`) | Yes | Preserved |
| `migrate` | `ulvo migrate` | `ulvo migrate` | Identical (`plan`, `report`, `apply`) | Yes | Preserved |

---

## 2. Universal Cache Subcommand Matrix

The cache management subsystem integrates previously fragmented cache behaviors into a unified, fail-closed interface:

| Subcommand | Flag Options | Execution Mode | Security Invariant |
| :--- | :--- | :--- | :--- |
| `ulvo cache` | None / `--json` | Read-only listing | In-memory traversal with fast cached metadata |
| `ulvo cache ls` | None / `--json` | Read-only listing | Synonymous with `ulvo cache` |
| `ulvo cache status` | None / `--json` | Read-only aggregation | Package-manager breakdown |
| `ulvo cache history` | None / `--json` | Read-only audit | Reads append-only receipt log |
| `ulvo cache clear` | `--python`, `--rust`, `--node`, `--all`, etc. | Preview Dry-Run | Computes candidates, generates HMAC-SHA256 plan |
| `ulvo cache clear` | `--apply --plan <ID>` | Atomic Deletion | Re-verifies file identity/links, writes receipt |
| `ulvo cache prune` | `--dry-run` | Read-only preview | Legacy alias (unreviewed delete blocked) |
| `ulvo cache gc` | `--max-gb <GB> --dry-run` | Read-only preview | Legacy alias (unreviewed delete blocked) |

---

## 3. Scripting Compatibility Verdict

Every command verified with `--json` outputs clean, ANSI-free, parseable JSON. No existing script parsing `ulvo ls --json`, `ulvo info --json`, or `ulvo status --json` will experience parsing failures or schema regressions.
