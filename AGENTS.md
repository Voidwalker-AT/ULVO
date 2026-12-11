# AGENTS.md — Using ULVO from AI Agents and Automation

ULVO is the authoritative runtime, dependency, and isolated execution layer for developer workstations and companion tools such as [UTAVO](https://github.com/Voidwalker-AT/UTAVO).

## Canonical Vault Configuration

Always configure a single canonical vault root in automation environments:

```powershell
ULVO_VAULT_ROOT=<path-to-canonical-ulvo-vault>
```

When isolating tests, also set `ULVO_CONFIG_ROOT=<isolated-config-dir>` so test runs do not mutate the user's primary configuration. Never allow unmanaged per-repository `.venv` directories or duplicate OS-drive caches to accumulate.

## CLI Execution Modes

- **Single-command ephemeral execution**: `ulvo exec -- <command...>`
- **Runtime-only (skip dependency materialization)**: `ulvo exec --mode runtime-only -- <command...>`
- **Multi-command reusable session**:
  1. `ulvo session start --name <session-name>`
  2. `ulvo session exec --name <session-name> -- <command...>`
  3. `ulvo session close --name <session-name>`
- **Resource catalog inspection**:
  - `ulvo catalog search <package> --json`
  - `ulvo catalog search <package>==<exact-version> --json`
  - Inspect `verification_level` (`metadata_validated` vs. cryptographic verification) and `duplicate_cache_records` before assuming integrity guarantees.

## Native Agent Protocol (`ulvo-agent.exe`, Protocol 2 TCP IPC)

Supported JSON operations with `request_id` correlation and structured error codes:
- `capabilities`, `status`, `ping`
- `reconcile_leases`, `enforce_cache_budget`, `maintenance_run`
- `inspect_project`, `session_start`, `session_exec`, `session_list`, `session_close`
- `job_submit`, `job_status`, `job_cancel`, `check_updates`, `shutdown`

Automatic maintenance runs on agent startup, periodic 60-second ticks, session completion, storage pressure, and graceful shutdown.

## Retention Classes (`A–H`, Fail-Closed)

| Class | Category | Cleanup Policy |
| --- | --- | --- |
| A | `ActiveLeased` | Protected while lease is active |
| B | `RequiredCanonical` | Protected canonical runtimes/caches |
| C | `ReusableCold` | Evictable only under explicit cache budget pressure |
| D | `DisposableExecution` | Automatically reclaimed on session/command exit |
| E | `IncompleteAcquisition` | Reclaimed as interrupted partial downloads |
| F | `DisposableBuildOutput` | Reclaimed after release staging |
| G | `PersistentProjectData` | Protected user/project state |
| H | `UnknownOrProtected` | Fail-closed — never automatically deleted |

## Resource Hygiene Rules

- Close all scoped ULVO sessions and any temporary `ulvo-agent.exe` instances before finishing a task.
- On Windows, launch non-interactive background commands with `CREATE_NO_WINDOW` (`0x08000000`) and log redirection rather than spawning stray console windows.
- Always share canonical `CARGO_HOME`, `RUSTUP_HOME`, and bounded `CARGO_TARGET_DIR` paths for Rust builds rather than creating project-local registries.
