# Command Compatibility Matrix: ULVO v1.2.0

**Audit Date:** 2026-11-08  
**Platform:** Windows 11 Enterprise x64  
**Binary:** `E:\Workspace\Active\ULVO\bin\ulvo.exe` (SHA-256: `ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b`)  
**Verdict:** 100% COMMAND COMPATIBILITY VERIFIED (PASS)

---

## 1. Primary Command Grouping & Matrix

Every command supported by ULVO is cataloged below, along with its group, aliases, human formatting, JSON schema, and tested exit codes:

| Functional Group | Command | Aliases | Description | JSON Supported | Normal Exit | Error Exit |
| :--- | :--- | :--- | :--- | :---: | :---: | :---: |
| **Default** | `ulvo` | *(none)* | Compact workspace dashboard and quick start | Yes (`schema_version: 1`) | 0 | 1 |
| **Projects & Execution** | `ulvo ls` | `list` | Zero-scan project listing from durable registry | Yes (Array of projects) | 0 | 1 |
| | `ulvo info [PATH]` | *(none)* | Nearest/explicit project connector inspection | Yes (`ProjectInspection`) | 0 | 1 |
| | `ulvo inspect <PATH>` | *(none)* | Detailed project manifest inspection | Yes (`ProjectInspection`) | 0 | 1 |
| | `ulvo project init` | *(none)* | Initialize `.ulvo/manifest.toml` connector | Yes | 0 | 1 |
| | `ulvo project status` | *(none)* | Check nearest project connector health | Yes | 0 | 1 |
| | `ulvo project doctor` | *(none)* | Run diagnostic checks on project connector | Yes | 0 | 1 |
| | `ulvo workspace scan` | *(none)* | Scan workspace roots for candidate projects | Yes | 0 | 1 |
| | `ulvo run -- <CMD>` | *(none)* | Execute command in project virtual environment | Subprocess transparent | Exit code of child | 1 |
| | `ulvo exec -- <CMD>` | *(none)* | Execute tool via Unified Execution Gateway | Subprocess transparent | Exit code of child | 1 |
| **Environments & Runtimes** | `ulvo env` | `env status` | Nearest project environment status | Yes (`EnvStatusReport`) | 0 | 1 |
| | `ulvo env status <PATH>` | *(none)* | Explicit project environment status | Yes (`EnvStatusReport`) | 0 | 1 |
| | `ulvo env audit` | `env ls` | Audit all materialized environments in vault | Yes (`AuditReport`) | 0 | 1 |
| | `ulvo env prune` | *(none)* | Reclaim inactive environments (dry run preview) | Yes (`PrunePlan`) | 0 | 1 |
| | `ulvo inventory` | `tools` | Detect installed tools across ecosystems | Yes (`ToolInventory`) | 0 | 1 |
| | `ulvo inventory --verify` | *(none)* | Probe detected tools for exact version strings | Yes (`ToolInventory`) | 0 | 1 |
| | `ulvo vault cas list` | *(none)* | List objects in content-addressable storage | Yes | 0 | 1 |
| | `ulvo vault cas verify` | *(none)* | Cryptographic integrity verification of CAS | Yes | 0 | 1 |
| | `ulvo toolchain inventory`| *(none)* | Detect external language toolchains | Yes | 0 | 1 |
| | `ulvo toolchain adopt` | *(none)* | Adopt external toolchain under vault governance | Yes (`ToolchainAdoptionPlan`) | 0 | 1 |
| | `ulvo catalog list` | *(none)* | List available immutable language runtimes | Yes | 0 | 1 |
| **Storage & Caches** | `ulvo cache` | `cache ls` | Package cache summary across all ecosystems | Yes (`CacheInventory`) | 0 | 1 |
| | `ulvo cache status` | *(none)* | Physical/logical allocation by package store | Yes (`CacheStatusReport`) | 0 | 1 |
| | `ulvo cache clear` | `cache clean` | Generate dry-run cache cleanup plan | Yes (`CacheCleanupPlan`) | 0 | 1 |
| | `ulvo cache history` | *(none)* | Audit log of previous cleanup receipts | Yes (Array of receipts) | 0 | 1 |
| | `ulvo storage report` | *(none)* | Storage breakdown, deduplication & NTFS savings| Yes (`StorageReport`) | 0 | 1 |
| **Diagnostics** | `ulvo status` | *(none)* | Local workspace dashboard (same as default) | Yes (`schema_version: 1`) | 0 | 1 |
| | `ulvo logs` | `logs list` | List recent operation diagnostic records | Yes (Array of logs) | 0 | 1 |
| | `ulvo logs show <ID>` | *(none)* | View structured diagnostic log by ID | Yes (`DiagnosticRecord`) | 0 | 1 |
| | `ulvo gpu detect` | *(none)* | Detect physical GPU hardware and driver | Yes (`GpuTelemetry`) | 0 | 1 |
| | `ulvo gpu inspect` | *(none)* | Inspect project GPU framework compatibility | Yes (`GpuInspection`) | 0 | 1 |
| | `ulvo doctor` | *(none)* | Full control plane health diagnostic check | Yes (`DoctorReport`) | 0 | 1 |
| | `ulvo doctor --deep` | *(none)* | Deep vault integrity and setup verification | Yes (`DoctorReport`) | 0 | 1 |
| **System & Advanced** | `ulvo setup status` | *(none)* | Check first-run configuration status | Yes (`SetupStatus`) | 0 | 1 |
| | `ulvo setup plan` | *(none)* | Create first-run initialization plan | Yes (`SetupPlan`) | 0 | 1 |
| | `ulvo repair --plan` | *(none)* | Generate dry-run metadata repair plan | Yes (`RepairPlan`) | 0 | 1 |
| | `ulvo repair --apply` | *(none)* | Apply reviewed metadata repair plan | Yes (`RepairReceipt`) | 0 | 1 |
| | `ulvo migrate report` | *(none)* | Generate Python environment migration report | Yes (`MigrationReport`) | 0 | 1 |
| | `ulvo agent status` | *(none)* | Query background reconciliation agent | Yes (`AgentDiagnosticsReport`) | 0 | 1 |
| | `ulvo agent start` | *(none)* | Start background agent daemon | Yes (`AgentResponse`) | 0 | 1 |
| | `ulvo agent stop` | *(none)* | Graceful shutdown of background agent | Yes (`AgentResponse`) | 0 | 1 |
| | `ulvo agent restart` | *(none)* | Graceful restart of background agent | Yes (`AgentResponse`) | 0 | 1 |
| | `ulvo ps` | `processes` | List active ULVO-owned processes and leases | Yes (Array of leases) | 0 | 1 |

---

## 2. Global Presentation Options

Global flags are uniformly accepted by all subcommands and honored regardless of position:

```text
Options:
      --color <COLOR>              Color policy; NO_COLOR and --no-color take precedence [default: auto] [possible values: auto, always, never]
      --no-color                   Disable color on both output streams, including help
      --ascii                      Use ASCII status symbols; filenames and values remain unchanged
      --json                       Emit pure machine-readable JSON without ANSI codes
      --vault-root <VAULT_ROOT>    Explicit workstation vault root override
      --config-root <CONFIG_ROOT>  Explicit configuration and diagnostic store root override
  -h, --help                       Print help
  -V, --version                    Print version
```

---

## 3. Exit Code Semantics

The CLI strictly standardizes exit codes across all commands:
- `0`: Operation completed successfully with full verification.
- `1`: Operation failed due to domain error (e.g. missing manifest, dirty working tree, unquiesced processes, verification mismatch).
- `2`: Command-line parse error (invalid arguments or missing required parameters, emitted by Clap).
