# ULVO v1.3.0 — Canonical Resource-Centric Execution Architecture

Contributor navigation: [maintained tests and development](CONTRIBUTING.md), [canonical architecture guide](docs/ULVO_V1_3_0_CANONICAL_ARCHITECTURE_GUIDE.md), and [agent-first workflow guide](AGENTS.md).

**Windows 11 x64 Stable Release (`ulvo.exe` + `ulvo-agent.exe`)**

ULVO (Universal Language & Virtual Environment Orchestrator) permanently stores **unique compatible canonical resources**—language runtimes, compilers/toolchains, canonical package artifacts, resource indexes, and project registry metadata—rather than permanent project-specific dependency environments. Individual projects retain full ownership of their source code, native manifests, lockfiles, persistent application data, and thin `.ulvo/manifest.toml` connector specifications.

## Resource-Centric Architecture & Zero Permanent Environments

- **ULVO permanently owns**: Unique runtime distributions (`vault/runtimes`), compilers and toolchains (`vault/toolchains`), canonical package artifacts (`vault/packages`), resource indexes/metadata (`vault/registry`), and bounded operational receipts (`vault/receipts`).
- **Projects permanently own**: Source code, `.ulvo/manifest.toml`, native dependency declarations (`pyproject.toml`, `requirements.txt`, `package.json`, etc.), lockfiles, and persistent application data.
- **Temporary execution sessions**: Whenever a command runs via `ulvo run`, `ulvo session`, or `ulvo-agent`, ULVO materializes an isolated temporary execution environment under `vault/scratch/sessions/<session_id>/env` with atomic ownership metadata (`.ulvo_session_ownership.json`) and automatically reclaims it on completion, failure, timeout, or cancellation.
- **Legacy environment retirement & deprecated `--keep-env`**: Permanent project-specific environments under `vault/environments/python` are retired. Legacy `--keep-env` flags and `policy = "persistent"` manifests are normalized to temporary scratch sessions and never create permanent project environments.

## Quick Start, Installation & Migration

1. Place matched `ulvo.exe` and `ulvo-agent.exe` from the `v1.3.0` release in your target `bin/` directory and verify SHA-256 hashes against `SHA256SUMS.txt`.
2. Confirm binary identity:
   ```powershell
   ulvo --version         # ulvo 1.3.0
   ulvo-agent --version   # ulvo-agent 1.3.0
   ulvo doctor --deep --json
   ```
3. Migrate or initialize a project connector (`.ulvo/manifest.toml`):
   ```powershell
   ulvo migrate plan <project-path>
   ulvo migrate apply <project-path>
   ```
4. Run commands in automatically reclaimed disposable environments:
   ```powershell
   ulvo run <project-path> -- python script.py
   ulvo exec -- node -e "console.log(process.version)"
   ```
5. Reuse a scoped session across multiple commands, then close deterministically:
   ```powershell
   ulvo --json session start <project-path>
   ulvo session exec <session-id> -- pytest
   ulvo --json session close <session-id>
   ```

For isolated vaults, pass `--vault-root <path>` / `--config-root <path>` or set `ULVO_VAULT_ROOT` / `ULVO_CONFIG_ROOT`.

## Native Agent Interface (Protocol 2)

AI agents and automation tools should use `ulvo-agent.exe` (Protocol 2 authenticated local TCP IPC) rather than spawning repeated CLI processes:
- Start an agent with `ulvo-agent run --port 0 --vault <vault-path>` (publishes `agent.port` and `agent.token`).
- Supports `capabilities`, `ping`, `status`, `session_start`, `session_exec`, `session_list`, `session_close`, `job_submit`, `job_status`, `job_cancel`, `reconcile_leases`, `maintenance_run`, and `shutdown`.
- Every completed execution emits an authoritative `ulvo.execution_receipt.v1` receipt with `cleanup_verdict` and `resolved_resources`. See [AGENTS.md](AGENTS.md) for the complete Protocol 2 workflow.

## Automatic Anti-Bloat Maintenance & Offline Reconstruction

- **Automatic cleanup**: Disposable sessions are reclaimed immediately after normal exit, non-zero exit, timeout, or cancellation. Dead-owner sessions are safely swept via `ulvo session prune` or automatic maintenance.
- **Offline reconstruction**: Because canonical runtimes and packages are stored persistently in `vault/runtimes` and `vault/packages` (including GPU/CUDA wheels), projects—including PyTorch/CUDA workloads—reconstruct isolated execution environments completely offline (`UV_OFFLINE=1`) without re-downloading dependencies.
- **Conservative canonical retention**: Automatic maintenance never evicts required canonical resources, active leased sessions, or unknown directories without verified ULVO ownership metadata.

## Security Boundaries & Troubleshooting

- **Fail-closed ownership & containment**: ULVO verifies canonical path containment, rejects symlinks/reparse points on reclamation targets, and refuses to delete directories lacking valid `.ulvo_session_ownership.json` ownership metadata (never age-only deletion of unknown directories).
- **Canonical mutation isolation**: Mutations inside a disposable session's `site-packages` never corrupt canonical package stores.
- **Troubleshooting**:
  - Run `ulvo doctor --deep --json` to inspect vault health, runtimes, GPU, and storage.
  - Run `ulvo --json session ls` and `ulvo --json session prune` to inspect or safely sweep dead-owner sessions.
  - See [docs/ULVO_V1_3_0_CANONICAL_ARCHITECTURE_GUIDE.md](docs/ULVO_V1_3_0_CANONICAL_ARCHITECTURE_GUIDE.md) and [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md) for detailed recovery steps.
