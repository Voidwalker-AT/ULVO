# ULVO Three-Layer Dynamic Execution Architecture

## Core Principle
1. **ULVO owns reusable canonical resources (Layer A)**: runtimes (`vault/runtimes/`), native package caches (`vault/packages/python/uv-cache/`), shared packages (`vault/packages/python/shared/`), toolchains, and compatibility metadata.
2. **Each project owns its environment specification (Layer B)**: `<project>/.ulvo/manifest.toml` referencing authoritative native dependency manifests (`pyproject.toml`, `requirements.txt`, lockfiles) plus portable compatibility metadata (`abi`, `build_variant`, `extras`, `dependency_groups`, `install_project`) and portable `<project>/.ulvo/resource-map.json` (`ulvo.resource_map.v1`, containing zero machine-local paths or credentials).
3. **Execution sessions own temporary materialized environments (Layer C)**: each execution session materializes into an isolated directory under `ULVO_SCRATCH_ROOT` or `vault/scratch/sessions/<session_id>/env` on the same volume as the canonical cache (enabling fast native `uv` hardlink/CoW projection with zero permanent accumulation in `vault/environments/`).

## Session CLI & Native Execution Receipts
- `ulvo session start [project_path] [--session-id <id>]` — materializes a session-scoped environment in the scratch root and writes portable `.ulvo/resource-map.json`.
- `ulvo session exec <session_id> [--receipt-file <path>] -- <command...>` — executes inside the active session without reconstructing the environment.
- `ulvo session close <session_id>` — verifies ownership sentinel, reparse-point safety, and active PID leases (failing closed with `SKIPPED_ACTIVE_LEASES` if live consumers exist), then reclaims only `<scratch_root>/<session_id>`.
- `ulvo session ls` / `ulvo session prune` — lists sessions and reclaims dead-owner stale sessions.
- `ulvo run [--session <id>] [--receipt-file <path>] [project_path] -- <command...>` — defaults to an isolated dynamic session in the scratch root and writes an out-of-band `ulvo.execution_receipt.v1` JSON receipt separating child stdout/stderr from authoritative native exit code, session/instance IDs, `portable_spec_hash`, timing breakdown, and cleanup verdict.

## Current Limitations
- Native dynamic session materialization is implemented for the Python (`uv`) execution pipeline; other ecosystems (Node/Rust/C++/Java/Go/Ruby) continue using ULVO's unified toolchain gateway without Python-style virtual environments.
- Target code running with the same OS user permissions as ULVO could still access local filesystem paths; `--receipt-file` separates child stdout from ULVO metadata and prevents stdout JSON spoofing, rather than providing OS-level sandbox isolation.
