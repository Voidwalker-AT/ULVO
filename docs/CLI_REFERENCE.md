# ULVO CLI Reference (`v1.4.0`)

## Core Commands

| Command | Description |
| --- | --- |
| `ulvo --version` | Print installed ULVO CLI version (`ulvo 1.4.0`). |
| `ulvo doctor` | Verify vault structure, managed runtimes, and environment health. |
| `ulvo exec [--mode <auto\|runtime-only>] -- <cmd...>` | Execute a command inside an isolated ephemeral environment with automatic cleanup on exit. |
| `ulvo session start --name <name>` | Start a reusable scoped execution session. |
| `ulvo session exec --name <name> -- <cmd...>` | Run a command inside an active scoped session. |
| `ulvo session list` | List active scoped sessions and lease state. |
| `ulvo session close --name <name>` | Close a scoped session and reclaim disposable execution state. |
| `ulvo catalog search <query> [--json]` | Search cached and remote package inventory (supports exact specs like `torch==2.6.0`). |
| `ulvo gc [--dry-run]` | Inspect or reclaim disposable execution and incomplete acquisition artifacts under Retention Classes `A–H`. |

## Companion Binaries

- `ulvo-agent.exe`: Protocol 2 local TCP IPC daemon for persistent session management, job queuing, and periodic 60s maintenance.
- `ulvo-desktop.exe`: Tauri v2 Desktop Control Center.

## Key Environment Variables

- `ULVO_VAULT_ROOT`: Canonical single-root directory for runtimes, toolchains, and package caches.
- `ULVO_CONFIG_ROOT`: Optional override for configuration directory isolation (recommended for automated tests).
