# ULVO v1.3.0 — Canonical Resource Architecture & Operator Guide

ULVO v1.3.0 establishes a resource-centric execution architecture: **ULVO permanently stores unique, compatible canonical resources—never permanent project-specific dependency environments.** Execution environments are materialized temporarily inside isolated scratch sessions and automatically reclaimed when work finishes.

---

## 1. Authoritative Ownership Model

- **ULVO Vault Permanently Owns**:
  - Unique runtime distributions (`vault/runtimes/`)
  - Unique compiler and toolchain distributions (`vault/toolchains/`)
  - Unique compatible canonical package artifacts (`vault/packages/`)
  - Canonical resource indexes, metadata, and project registry (`vault/registry/`, `vault/config/`)
- **Individual Projects Permanently Own**:
  - Source code
  - `.ulvo/manifest.toml` specification
  - Native dependency declarations and lockfiles (`pyproject.toml`, `package.json`, `Cargo.toml`, `*.csproj`, etc.)
  - Portable resource maps and persistent application data

## 2. Installation & First Execution

Place `ulvo.exe` and `ulvo-agent.exe` in a directory on your `PATH`, then verify both binaries report matching version `1.3.0`:

```bash
ulvo --version
ulvo-agent --version
```

Initialize and run a project in one step:

```bash
ulvo init /path/to/project
ulvo run /path/to/project -- python -c "import sys; print(sys.prefix)"
```

`ulvo run` materializes a temporary isolated execution environment from canonical vault resources, runs the command, records an execution receipt, and automatically reclaims the temporary environment on exit.

## 3. Project-Native `.ulvo` Specifications

Each project declares its runtime and lifecycle policy in `.ulvo/manifest.toml`:

```toml
schema_version = 1

[project]
name = "example-service"
ecosystem = "python"

[runtime]
version = "3.13"

[lifecycle]
policy = "ephemeral"
allow_reclaim_on_quiescence = true
```

## 4. Runtime Selection & Dependency Resolution

ULVO resolves the requested runtime version from `vault/runtimes/` and satisfies project dependencies against canonical package artifacts in `vault/packages/` (including offline wheel caches and immutable shared package stores). Incompatible CPU/CUDA, ABI, or architecture variants are never merged.

## 5. Canonical Resource Storage & Mutation Isolation

Canonical resources under `vault/packages/` are treated as read-only inputs to temporary sessions. Disposable execution environments are isolated under `vault/scratch/sessions/<session_id>/env` so mutations inside a running workload cannot corrupt canonical vault packages or sibling sessions.

## 6. Scoped Sessions (Multi-Step Workloads)

For interactive workflows, test suites, or multi-command agent runs that reuse one temporary environment across multiple commands:

```bash
ulvo session start /path/to/project --json
ulvo session exec <session_id> -- pytest -q
ulvo session ls --json
ulvo session close <session_id> --json
```

Closing a session immediately reclaims its temporary environment directory and verifies zero residual session state.

## 7. Native Agent Protocol 2

Long-lived tools and orchestrators (such as UTAVO or desktop clients) communicate with `ulvo-agent` over localhost TCP using newline-delimited JSON Protocol 2:

```bash
ulvo-agent --vault /path/to/vault run --port 0
```

- Discovery file: `<vault>/agent.instance.json` (`port`, `instance_id`)
- Auth token file: `<vault>/agent.token`
- Request envelope:
  ```json
  {
    "protocol_version": 2,
    "auth_token": "<token>",
    "expected_instance": "<instance_id>",
    "request_id": "<uuid>",
    "action": { "action": "ping" }
  }
  ```

Supported actions include `ping`, `get_status`, `session_start`, `session_exec`, `session_close`, `session_list`, asynchronous job submission/polling/cancellation, and graceful shutdown.

## 8. Automatic Cleanup & Crash Safety

ULVO writes atomic ownership metadata (`.ulvo_session_ownership.json`) and a `Materializing` session record (`.ulvo_session.json`, including `owner_pid` and OS process creation timestamp) **before** environment materialization begins.

- **Normal / Error / Timeout / Cancellation Exit**: Reclaims disposable session immediately.
- **Owner Crash / PID Reuse**: `ulvo session prune` checks both PID liveness and process creation time; provably dead owners with valid ownership metadata are reclaimed cleanly.
- **Fail-Closed Safety Invariant**: Slow live materializations are **never** deleted based on age alone. Metadata-less, corrupted, reparse-point, or unrecognized directories are **always preserved** for explicit operator review.

## 9. Storage Pressure & Cache Governance

Inspect vault storage and cache status without mutating canonical artifacts:

```bash
ulvo cache status --json
ulvo cache clear --dry-run --json
```

Automatic maintenance reclaims disposable execution state without indiscriminately deleting canonical package caches required for offline reconstruction.

## 10. Offline Execution

Once canonical runtimes and packages are present in the vault, `ulvo run` and `ulvo session start` reconstruct complete isolated environments (including GPU/CUDA Python stacks) strictly offline without network access.

## 11. Legacy Environment Migration & Deprecated `--keep-env`

- **Legacy `policy = "persistent"`**: Treated as a deprecated compatibility hint; ULVO executes in disposable scratch sessions and does not create new permanent environments under `vault/environments/`.
- **Deprecated `--keep-env`**: Preserves a disposable **reusable scratch session** (identified in the execution receipt as `session_id`) rather than creating a permanent project environment directory. Reclaim when finished via `ulvo session close <session_id>`.
- **Retiring Legacy Environments**: Audit historical directories under `vault/environments/` for active leases, unique user files, and canonical hardlink aliases before retiring them via an operator-approved plan.

## 12. Troubleshooting

- **Missing `.ulvo/manifest.toml`**: Run `ulvo init <project>` (ULVO fails closed when no manifest exists).
- **Stale session after abrupt power loss**: Run `ulvo session ls --json` followed by `ulvo session prune --json`.
- **Unknown-ownership directory preserved**: Inspect the directory manually for unique data; automatic reclamation intentionally refuses to delete directories without valid ownership metadata.

## 13. Security & Isolation Limitations

ULVO provides process-level and filesystem-path isolation for temporary environments, atomic ownership checks, reparse-point rejection, and authenticated localhost-only agent IPC. It is **not** a kernel sandbox or VM boundary: untrusted code executed inside a session runs with the invoking user's OS privileges.
