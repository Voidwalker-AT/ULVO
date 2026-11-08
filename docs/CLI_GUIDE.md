# ULVO Command-Line Interface (CLI) Guide

**ULVO — Universal Language & Virtual Environment Orchestrator**  
Version: `v1.2.0`  
Platform: Windows (PowerShell 5.1 & PowerShell 7+), Linux/WSL

---

## 1. Overview & CLI Architecture

ULVO provides a fast, resilient, and unified command-line interface engineered for orchestrating multi-language toolchains, virtual environments, content-addressable storage, and universal package caches.

### Key Architectural Pillars:
- **Zero-Scan Daily Inspection**: Invoking `ulvo`, `ulvo ls`, `ulvo info`, or `ulvo ps` reads only bounded local metadata files; it never triggers background filesystem crawls, network requests, or spawned agent processes.
- **Fail-Closed Governance**: Destructive actions (cache cleanups, environment retirements, metadata repairs) are strictly two-phase operations requiring explicit dry-run preview plans signed with cryptographic HMACs before execution.
- **Adaptive Terminal Presentation**: Full 24-bit ANSI/VT color palettes with automatic detection of redirection, NO_COLOR standards, narrow terminals, Windows console VT modes, and legacy ASCII environments.
- **Pure ASCII JSON Escaping**: All `--json` machine-readable output escapes non-ASCII characters (`\uXXXX`) to prevent codepage corruption across legacy Windows PowerShell 5.1 (OEM 437/850) and modern PowerShell 7 (UTF-8).
- **Sub-50ms Response Times**: Fast command execution using Rust and zero-syscall in-memory metadata reading.

---

## 2. Global Options & Terminal Presentation

ULVO supports standardized presentation and diagnostic flags across all subcommands. Global presentation flags take precedence over subcommands and environment configurations.

### Command-Line Presentation Flags:
- `--color <WHEN>`: Control colored output. Choices: `auto` (default), `always`, `never`.
- `--no-color`: Disable all ANSI color and styling (honors the standard `NO_COLOR` environment variable).
- `--ascii`: Force plain ASCII characters; replaces Unicode box-drawing (`─`, `│`, `✔`, `✖`) with standard ASCII equivalents (`-`, `|`, `OK`, `FAIL`).
- `--json`: Emit pure machine-readable JSON to stdout without any ANSI escapes or decorative text.

### Vault & Configuration Overrides:
- `--vault-root <DIR>`: Path to the authoritative ULVO workstation vault (defaults to `vault` in nearest workspace or configured location).
- `--config-root <DIR>`: Path to ULVO state and diagnostic configuration directory (defaults to `.ulvo`).

---

## 3. Getting Started & Default View

Running `ulvo` with no arguments produces a compact, modern status dashboard and quick-start guidance:

```text
  ◆ ULVO                                      v1.2.0
  Universal Language & Virtual Environment Orchestrator
  ───────────────────────────────────────────────────────

  WORKSPACE
  ● Vault       E:\Workspace\Active\ULVO\vault
  ● Project     E:\Workspace\Active\ULVO
  ● Agent       Not queried
  ● Status      No health check performed

  QUICK START
  › ulvo ls                 Browse projects
  › ulvo info               Inspect current project
  › ulvo env                Environment status
  › ulvo cache              Manage caches
  › ulvo doctor             Run diagnostics

  ───────────────────────────────────────────────────────
  Run ulvo --help for all commands.
```

In plain ASCII terminals or redirected pipes, ULVO automatically emits clean ASCII fallbacks (`*`, `>`, `-`) without color or Unicode distortion.

---

## 4. Canonical Command Catalog

Commands in `ulvo --help` are categorized into five functional domains:

### 1. PROJECTS & EXECUTION
Commands for inspecting and executing tasks within isolated project environments.

| Command | Aliases | Description |
| :--- | :--- | :--- |
| `ulvo ls` | `list` | List recorded projects from registry without filesystem rescanning. |
| `ulvo info [PATH]` | | Inspect nearest project or specified path, showing active runtimes, manifest, and environment state. |
| `ulvo inspect [PATH]` | | Comprehensive project inspection with dependency and file identity details. |
| `ulvo project <CMD>` | | Manage project connectors, initialization, resolution, and health diagnostics. |
| `ulvo workspace <CMD>` | | Workspace-wide scanning, environment detection, and deduplication auditing. |
| `ulvo run [PATH] -- <CMD>` | | Run a command or test suite within the project's hermetic virtual environment. |
| `ulvo exec [--tool <T>] -- <CMD>` | | Execute a binary through the ULVO Unified Execution Gateway without activating a full project environment. |

### 2. ENVIRONMENTS & RUNTIMES
Commands for inspecting, auditing, and provisioning materialized language runtimes.

| Command | Aliases | Description |
| :--- | :--- | :--- |
| `ulvo env status <PATH>` | | Check environment state, active locks, processes, and storage allocation for a project. |
| `ulvo env reclaim <PATH>` | | Safely reclaim and retire a project virtual environment if quiesced (no active processes). |
| `ulvo env audit` | `ls`, `list` | Comprehensive audit of all materialized environments in the vault. |
| `ulvo env prune [--dry-run]` | | Reclaim inactive, orphaned, or aborted environments across the workstation. |
| `ulvo inventory` | `tools` | List detected tools and runtimes; probe underlying versions with `--verify`. |
| `ulvo vault <CMD>` | | Inspect authoritative vault layout, integrity, CAS storage, and runtimes. |
| `ulvo toolchain <CMD>` | | Manage language toolchains (MSYS2, Rustup, Go, Python, OpenJDK). |
| `ulvo catalog <CMD>` | | Search, inspect, and provision pre-configured immutable language runtimes. |

### 3. STORAGE & CACHES
Commands for managing package managers, caches, content-addressable storage, and disk space.

| Command | Aliases | Description |
| :--- | :--- | :--- |
| `ulvo cache` | `ls`, `list` | Display the universal cache inventory, physical/logical usage, and disposable status. |
| `ulvo cache status` | | Show exact physical allocation broken down by package manager. |
| `ulvo cache history` | | View historical cleanup receipts, reclaimed bytes, and cryptographic audit log. |
| `ulvo cache clear` | `clean` | Plan or apply safe cache cleanup (preview dry-run by default; applies via `--apply --plan <ID>`). |
| `ulvo storage report [PATH]` | | Comprehensive storage allocation, deduplication, and NTFS savings report. |

### 4. DIAGNOSTICS
Commands for telemetry, health validation, hardware inspection, and operational logs.

| Command | Aliases | Description |
| :--- | :--- | :--- |
| `ulvo status` | | Concise local status and getting-started guidance. |
| `ulvo logs [list\|show\|export]`| | Bounded, structured operation diagnostics and audit receipts. |
| `ulvo gpu` | | Inspect GPU topology, VRAM allocation, and CUDA compute capability. |
| `ulvo doctor` | | System-wide diagnostic check verifying vault durability, execution gateway, runtimes, and GPU. |

### 5. SYSTEM & ADVANCED
Commands for workstation administration, repair, migration, and background services.

| Command | Aliases | Description |
| :--- | :--- | :--- |
| `ulvo setup` | | Offline first-run setup; initializes registry and local defaults. |
| `ulvo repair` | | Plan or explicitly apply reversible metadata repairs. |
| `ulvo migrate <CMD>` | | Plan and execute non-destructive project migration into ULVO management. |
| `ulvo agent <CMD>` | | Manage the background reconciliation agent (`status`, `start`, `stop`, `restart`, `reconcile`). |
| `ulvo ps` | `processes` | List active ULVO-owned background processes and environment leases. |

---

## 5. Universal Cache Management & Safe Reclamation

ULVO provides unified cache governance across multiple language ecosystems (Python/uv, Rust/Cargo, Node.js/npm, Java/Maven/Gradle, Ruby/RubyGems, Go, C/C++ pacman, .NET/NuGet).

### Cache Classifications:
1. **UlvoOwnedDisposable**: Unreferenced build artifacts, transient scratch material, or wheels with 0 active references. Eligible for safe cleanup.
2. **UlvoOwnedShared**: Downloaded tarballs, wheel archives actively hardlinked into virtual environments, and content-addressed stores. Protected from deletion to guarantee offline reproducibility.
3. **ExternalPackageManager**: Caches managed externally by language tools (e.g. Cargo registry, npm cache).
4. **ActiveEnvironment**: Materialized project virtual environments. Strictly protected against cache cleanups.

### 2-Phase Safe Cleanup Protocol:
ULVO enforces a strict two-phase dry-run-first policy. Unreviewed or autonomous deletions are physically impossible.

#### Phase 1: Generate Cleanup Plan (Dry Run)
```powershell
# Preview disposable cache across all ecosystems
ulvo cache clear

# Target specific ecosystems
ulvo cache clear --python
ulvo cache clear --rust
ulvo cache clear --node
ulvo cache clear --all
```

Output:
```text
ULVO Cache Cleanup Plan: plan_cache_20261107_abcdef12
  Vault Root         E:\Workspace\Active\ULVO\vault
  Target Ecosystem   Python (uv-cache)
  Total Candidates   12 unreferenced packages
  Estimated Physical 4687.63 MB (4.69 GB)
  Estimated Logical  4687.63 MB (4.69 GB)
  Offline Impact     Wheels will require re-download if requested offline

  Plan Authorization:
    Plan ID:    plan_cache_20261107_abcdef12
    HMAC-SHA256: 4a55fa78ec1d5a3e3e49fed18f588c3694b100b5

To execute this plan, review the candidates above and run:
  ulvo cache clear --apply --plan plan_cache_20261107_abcdef12
```

#### Phase 2: Explicit Plan Application
```powershell
ulvo cache clear --apply --plan plan_cache_20261107_abcdef12
```
During execution, ULVO:
1. Validates the plan ID and verifies the cryptographic HMAC signature.
2. Checks that the plan has not expired (maximum 15-minute validity window).
3. Re-opens each target file with `FILE_FLAG_BACKUP_SEMANTICS` and `FILE_SHARE_DELETE` to verify file index, volume serial number, and link count.
4. Refuses deletion if any file has been modified, acquired a new hardlink, or is a symlink/reparse point.
5. Writes an immutable JSON audit receipt to the vault diagnostic store.

---

## 6. Automation & PowerShell Scripting

ULVO is designed for automated scripting in PowerShell 5.1, PowerShell 7+, and Bash.

### Machine-Readable JSON Pipeline (`--json`):
Every ULVO command supports `--json`. The JSON output is guaranteed to:
- Be pure valid JSON without decorative headings or trailing text.
- Be free of ANSI escape codes (`\x1b[...]`).
- Escape non-ASCII characters (`\uXXXX`) to prevent codepage corruption across PowerShell versions.

### PowerShell Scripting Examples:

#### 1. Extracting Cache Free Space in PowerShell:
```powershell
$cacheInfo = ulvo cache --json | ConvertFrom-Json
Write-Host "Total Cache: $([math]::Round($cacheInfo.total_physical_bytes / 1GB, 2)) GB"
Write-Host "Disposable:  $([math]::Round($cacheInfo.disposable_physical_bytes / 1MB, 2)) MB"
```

#### 2. Querying Active Projects:
```powershell
$projects = ulvo ls --json | ConvertFrom-Json
foreach ($p in $projects.projects) {
    Write-Host "Project: $($p.name) at $($p.path) [Runtime: $($p.runtime)]"
}
```

#### 3. Generating and Applying a Cache Cleanup Plan Automatically:
```powershell
# Generate plan in JSON
$plan = ulvo cache clear --python --json | ConvertFrom-Json
if ($plan.total_candidates -gt 0) {
    Write-Host "Generated plan $($plan.plan_id) for $($plan.estimated_physical_bytes) bytes."
    # Review criteria programmatically
    if ($plan.estimated_physical_bytes -gt 100MB) {
        $receipt = ulvo cache clear --apply --plan $plan.plan_id --json | ConvertFrom-Json
        Write-Host "Successfully reclaimed $($receipt.actual_physical_reclaimed_bytes) bytes."
    }
}
```

---

## 7. Performance Benchmarks

All ULVO CLI commands are benchmarked for interactive responsiveness with repeated cold and warm runs:

| Command | Cold Execution | Warm Median | Range (Min - Max) | Exit Code |
| :--- | :--- | :--- | :--- | :--- |
| `ulvo (default)` | 36.04 ms | **25.37 ms** | 24.93 - 26.80 ms | 0 |
| `ulvo --help` | 23.30 ms | **19.57 ms** | 16.92 - 20.36 ms | 0 |
| `ulvo --version` | 21.22 ms | **14.48 ms** | 13.04 - 17.45 ms | 0 |
| `ulvo status` | 31.38 ms | **25.33 ms** | 22.81 - 47.58 ms | 0 |
| `ulvo ls` | 32.81 ms | **23.11 ms** | 22.54 - 25.02 ms | 0 |
| `ulvo info` | 29.19 ms | **28.26 ms** | 27.79 - 32.21 ms | 0 |
| `ulvo cache` | 6519.63 ms | **2458.53 ms** | 2398.67 - 2507.04 ms | 0 |
| `ulvo logs` | 36.21 ms | **29.55 ms** | 27.46 - 32.66 ms | 0 |

*Measurements taken on Windows 11 NTFS, candidate release build `ae113bb2`, 5 runs per command (3 runs for multi-store cache audit).*

---

## 8. Troubleshooting & Common Questions

### Q: Why does `ulvo cache clear` not delete files immediately?
**A**: ULVO prioritizes workstation safety above all else. `ulvo cache clear` is strictly a read-only preview that computes candidate files and generates a signed HMAC plan. To perform actual deletion, you must pass `--apply --plan <plan_id>`.

### Q: Why are some extracted wheel packages marked as NOT disposable?
**A**: UV creates NTFS hardlinks between `archive-v0` and active project virtual environments. Deleting a hardlinked wheel in the cache would break the virtual environment. ULVO detects active link counts (`link_count > 1`) and classifies those packages as `UlvoOwnedShared` (essential).

### Q: Can I run ULVO with colors forced on a redirected stream?
**A**: Yes, pass `--color=always`. ULVO will initialize Windows VT console mode (`SetConsoleMode`) and output ANSI styling even if stdout is redirected to a pipeline.

### Q: How do I verify ULVO vault integrity?
**A**: Run `ulvo doctor` or `ulvo vault cas verify`. These commands inspect the content-addressable store, verify SHA-256 digests against manifests, and check toolchain durability.
