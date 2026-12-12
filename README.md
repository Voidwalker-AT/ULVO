# ULVO

**Local-first runtime vault, execution isolation, session reuse, and plan-bound storage reclamation for developers and AI agents.**

[![Release](https://img.shields.io/github/v/release/Voidwalker-AT/ULVO?color=3b82f6)](https://github.com/Voidwalker-AT/ULVO/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![M8ven Verified](https://m8ven.ai/badge/mcp/voidwalker-at/ulvo?variant=verified)](https://m8ven.ai/mcp/voidwalker-at/ulvo?s=readme)

ULVO centralizes language runtimes and shared dependency caches in a canonical local vault, runs projects in isolated session-scoped environments without littering repositories with redundant `.venv` directories, and enforces fail-closed, plan-bound storage reclamation so unrelated files and active workloads are never touched.

---

## Key Capabilities

- **Universal Resource Lifecycle Management (`ulvo resource`)**: Acquire, verify, coexist, select, update, repair, and safely remove multi-version, multi-vendor runtimes and JDKs (Python, Eclipse Temurin, Amazon Corretto, Azul Zulu, Node.js, and CPU/CUDA package variants) with honest `DISCOVERY_ONLY` governance for license-gated vendors and strict ownership protection for external tools.
- **Canonical Runtime Vault & Deduplication**: Centralize Python and multi-ecosystem toolchains in a single content-addressable store instead of duplicating environments across every repository.
- **Session-Scoped Execution & Reuse**: Materialize disposable scratch environments (`ulvo run`, `ulvo session start/exec/close`) with automatic cleanup and zero permanent `.venv` clutter in target projects.
- **Fail-Closed Reclamation Safety**: Preview every reclamation plan before execution; stale, mismatched, or unapproved plans are rejected and unrelated files are preserved.
- **ULVO Desktop Control Center**: Native Tauri desktop app for Windows x64 featuring guided or Express Safe Review setup, catalog/inventory inspection, session monitoring, and local privacy controls.
- **Agent-Native & Optional UTAVO Acceleration**: Structured `--json` outputs across CLI commands and native execution-provider acceleration when paired with [UTAVO](https://github.com/Voidwalker-AT/UTAVO).

---

## Desktop Control Center

| Operational Dashboard | Runtime Catalog & Inventory |
| :---: | :---: |
| ![ULVO Dashboard](docs/assets/screenshots/ulvo-dashboard.png) | ![ULVO Catalog](docs/assets/screenshots/ulvo-catalog.png) |

| Execution & Sessions | Privacy & Diagnostics |
| :---: | :---: |
| ![ULVO Sessions](docs/assets/screenshots/ulvo-sessions.png) | ![ULVO Privacy](docs/assets/screenshots/ulvo-privacy.png) |

---

## Installation (Windows x64)

### Scoop (Recommended for CLI + Desktop)

```powershell
scoop bucket add ulvo-utavo https://github.com/Voidwalker-AT/scoop-bucket
scoop install ulvo-utavo/ulvo
```

### Windows Installer & Portable ZIP

Download the latest release from [GitHub Releases](https://github.com/Voidwalker-AT/ULVO/releases/tag/v1.5.3) and verify against `SHA256SUMS.txt`:

- **Installer (per-user, unsigned)**: `ULVO-v1.5.3-windows-x64-setup.exe`
- **Portable Archive**: `ULVO-v1.5.3-windows-x64-portable.zip` (contains `ulvo.exe`, `ulvo-agent.exe`, `ulvo-desktop.exe`, and `WebView2Loader.dll`)

> **WinGet**: Submission PR [`microsoft/winget-pkgs#503310`](https://github.com/microsoft/winget-pkgs/pull/503310) has passed automated validation and is awaiting community review.

---

## Quick Start

```powershell
# Check version and vault health
ulvo --version
ulvo status
ulvo doctor

# Initialize and register a Python project without creating a permanent .venv
ulvo project init ./my-project --ecosystem python
ulvo project register ./my-project

# Run a workload in a clean session-scoped environment
ulvo run ./my-project -- python -m pytest

# Reuse a session across multiple commands, then close cleanly
$sess = (ulvo session start ./my-project --json | ConvertFrom-Json).session_id
ulvo session exec $sess -- python -c "print('hello from ULVO session')"
ulvo session ls
ulvo session close $sess

# Preview reclaimable scratch environments (read-only dry run)
ulvo env prune --dry-run
```

---

## Platform Support Matrix

| Surface | Status | Notes |
| :--- | :--- | :--- |
| **Windows x64 CLI** | **Supported** | Full vault, execution gateway, session reuse, reclamation safety, Scoop/Installer/Portable distributions |
| **Windows x64 Desktop GUI** | **Supported** | Native Tauri + WebView2 control center (`ulvo-desktop.exe`) |
| **Linux x64 CLI** | **Experimental** | Core CLI, vault status, doctor, inventory, project init/register/inspect, ps, env audit/prune-preview, catalog/storage, and telemetry verified on Ubuntu x64 (12/15 checks); native Unix volume-capacity (`statvfs`) and vault registry auto-registration remain Windows-first |
| **Linux Desktop GUI** | **Out of Scope** | Not targeted in this release series |
| **macOS** | **Not Supported** | Not targeted in this release series |

---

## Privacy, Telemetry & Legal

ULVO operates **100% locally**. Optional diagnostic reporting is **disabled (`off`) by default** and never collects source code, command output, secrets, or personal file paths.

```powershell
ulvo telemetry status     # Verify disabled by default
ulvo legal privacy        # View Privacy Policy offline
ulvo legal terms          # View Terms of Use offline
ulvo legal license        # View MIT License offline
```

- [Privacy Policy](PRIVACY_POLICY.md)
- [Terms of Use](TERMS_OF_USE.md)
- [Telemetry Specification](TELEMETRY.md)
- [Security Policy](SECURITY.md)
- [Third-Party Notices](THIRD_PARTY_NOTICES.md)
- [MIT License](LICENSE)
