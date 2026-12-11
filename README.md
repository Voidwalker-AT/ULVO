# ULVO — Universal Language & Virtual Environment Orchestrator

[![Release](https://img.shields.io/badge/release-v1.4.1-blue.svg)](https://github.com/Voidwalker-AT/ULVO/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-green.svg)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-Windows%20x64-lightgrey.svg)](docs/INSTALLATION.md)
[![Built with Rust](https://img.shields.io/badge/language-Rust-DEA584.svg)](Cargo.toml)

A Rust-powered runtime and dependency orchestrator for developers and AI agents. Centralized resources, isolated execution, reusable environments, and automatic resource cleanup.

---

## Architecture Overview

```mermaid
flowchart LR
    C[Developer · AI Agent · UTAVO] --> S[ULVO CLI · Native Agent · Desktop Control Center]
    S --> V[Canonical Single-Root Vault]
    V --> R[Managed Runtimes & Toolchains]
    V --> P[Multi-Version Package & Wheel Cache]
    S --> E[Ephemeral Scoped Sessions]
    E --> G[Retention Classes A–H Automatic Cleanup]
```

ULVO eliminates duplicated per-repository virtual environments and scattered OS-drive caches by centralizing runtimes, toolchains, and package caches under a single canonical root (`ULVO_VAULT_ROOT`), while running commands inside isolated, automatically reclaimed ephemeral sessions.

---

## Key Capabilities

- **Canonical Single-Root Vault (`ULVO_VAULT_ROOT`)**: Centralizes language runtimes, toolchains, and package caches (`UV_CACHE_DIR`, `CARGO_HOME`, `RUSTUP_HOME`, etc.) so multiple repositories share one deduplicated offline-capable store.
- **Ephemeral Zero-Leak Execution (`ulvo exec`, `ulvo session`)**: Materializes dependencies on demand for a single command or reusable multi-command session and automatically cleans up scratch state on exit—including after failed commands.
- **Multi-Version & Hardware-Aware Resource Catalog (`ulvo catalog search`)**: Discovers locally cached Python/Rust/Node packages across multiple versions, ABI tags (`cp311`, `cp312`, `cp313`), and accelerator builds (CPU vs. CUDA `cu121`/`cu124`/`cu130`), with honest verification states (`metadata_validated` vs. cryptographic integrity) and exact-version matching (`pkg==x.y.z`).
- **Native Protocol 2 Agent (`ulvo-agent.exe`)**: Local TCP IPC daemon supporting capability discovery, session lifecycle, job submission/cancellation, lease reconciliation, cache budget enforcement, and periodic background maintenance.
- **Fail-Closed Retention Classes (`A–H`)**: Distinguishes `ActiveLeased`, `RequiredCanonical`, `ReusableCold`, `DisposableExecution`, `IncompleteAcquisition`, `DisposableBuildOutput`, `PersistentProjectData`, and `UnknownOrProtected`—never deleting unknown or active assets.
- **Desktop Control Center (`ulvo-desktop.exe`)**: Tauri v2 desktop application providing vault visibility, session monitoring, agent status, and maintenance controls.

---

## Quick Start

```powershell
# Check version and vault/runtime health
ulvo --version
ulvo doctor

# Run a dependency-bearing command without creating a permanent repo .venv
ulvo exec -- uv run --offline --with pydantic python -c "import pydantic; print(pydantic.__version__)"

# Reuse one isolated session across multiple commands
ulvo session start --name dev-check
ulvo session exec --name dev-check -- python --version
ulvo session close --name dev-check

# Search multi-version cached packages (including exact versions and CUDA variants)
ulvo catalog search pytorch --json
ulvo catalog search numpy --json
```

See [docs/QUICK_START.md](docs/QUICK_START.md) for a complete walkthrough.

---

## Installation & Distribution Status

- **Supported Platform**: Windows 10/11 x64 (`x86_64`). **Windows x86 (32-bit) is unsupported.**
- **Windows x64 Installer & Portable ZIP**: Built with Inno Setup 6 (`ULVO-v1.4.1-windows-x64-setup.exe`, unsigned per-user installer) and portable archive (`ULVO-v1.4.1-windows-x64-portable.zip`), bundling `ulvo.exe`, `ulvo-agent.exe`, `ulvo-desktop.exe`, and `WebView2Loader.dll`.
- **Package Managers (Current Status)**:
  - **GitHub Releases**: Published at `https://github.com/Voidwalker-AT/ULVO/releases` with verified `SHA256SUMS.txt` (`v1.4.1` adds fail-closed, deterministic `plan_id`-bound reclamation preview/apply safety across Desktop and services).
  - **WinGet (`VoidwalkerAT.ULVO`)**: Manifests validated locally via `winget validate`; not yet submitted to `microsoft/winget-pkgs`.
  - **Scoop**: Manifest prepared; not yet published to a public Scoop bucket.

See [docs/INSTALLATION.md](docs/INSTALLATION.md) for full install, upgrade, and uninstall instructions.

---

## Documentation

- [Installation Guide](docs/INSTALLATION.md)
- [Quick Start Guide](docs/QUICK_START.md)
- [Desktop Control Center Guide](docs/DESKTOP_GUIDE.md)
- [CLI Reference](docs/CLI_REFERENCE.md)
- [Benchmarks & Verification Evidence](docs/BENCHMARKS.md)
- [Troubleshooting](docs/TROUBLESHOOTING.md)
- [AI Agent & IPC Guide](AGENTS.md)
- [Companion Verification Workbench: UTAVO](https://github.com/Voidwalker-AT/UTAVO)

## License

ULVO is licensed under the [MIT License](LICENSE).

## Legal, Privacy & Optional Diagnostics

ULVO operates **locally by default** with optional diagnostic reporting set to **`off`**. No optional telemetry is collected or transmitted without explicit user opt-in.

- [MIT License](./LICENSE)
- [Terms of Use](./TERMS_OF_USE.md)
- [Privacy Policy](./PRIVACY_POLICY.md)
- [Telemetry Overview](./TELEMETRY.md) & [Data Inventory](./docs/privacy/DATA_INVENTORY.md)
- [Security Policy](./SECURITY.md)
- [Third-Party Notices](./THIRD_PARTY_NOTICES.md)

Manage local preferences anytime via `ulvo telemetry status --json`, `ulvo telemetry enable --level basic|extended`, `ulvo telemetry disable`, `ulvo telemetry preview`, `ulvo telemetry export`, `ulvo legal privacy`, or `Settings -> Privacy & Diagnostics` in ULVO Desktop.
