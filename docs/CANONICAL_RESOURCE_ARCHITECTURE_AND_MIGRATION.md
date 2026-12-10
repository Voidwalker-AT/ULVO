# ULVO 1.3.0 — Canonical Resource Architecture & Migration Guide

## 1. Architectural Convergence
Starting with **ULVO 1.3.0**, ULVO permanently owns only unique canonical resources:
- Unique runtime distributions (`vault/runtimes/`)
- Unique compiler and toolchain distributions (`vault/toolchains/`)
- Unique canonical package artifacts and caches (`vault/packages/`)
- Canonical metadata, indexes, project registry, and retention policies

Individual projects permanently own their source code, `.ulvo/manifest.toml`, dependency lockfiles, and portable resource maps. ULVO no longer creates permanent project-specific dependency trees under `vault/environments/python/`.

## 2. Disposable & Scoped Execution Sessions
All executions materialize isolated, mutation-safe environments under `vault/scratch/sessions/sess_*` and automatically reclaim them when complete:
- **One-shot execution**: `ulvo run <project> <cmd...>` materializes a disposable session and reclaims it automatically on exit (zero or non-zero).
- **Reusable scoped sessions (humans & AI agents)**:
  ```bash
  ulvo --json session start <project>
  ulvo session exec <session_id> -- <cmd...>
  ulvo session close <session_id>
  ```

## 3. Deprecation of `--keep-env` and Legacy `policy = "persistent"`
- Passing `--keep-env` or declaring `[lifecycle] policy = "persistent"` emits a deprecation warning on `stderr` and routes execution onto a reusable, lifetime-bound session under `vault/scratch/sessions/`.
- No directory is ever created under `vault/environments/python/`.
- Projects should migrate `.ulvo/manifest.toml` from `policy = "persistent"` to `policy = "ephemeral"`.

## 4. Canonical Mutation Isolation
- Session materialization enforces `UV_LINK_MODE=copy` and isolated copy semantics (`copy_tree_isolated`) for shared GPU/CUDA packages.
- Direct file mutation, atomic replacement, or `.pyc` generation inside a session cannot modify canonical vault packages or concurrent peer sessions.

## 5. Atomic Ownership & Safe Maintenance (`ulvo session prune`)
- Before materialization begins, ULVO atomically writes `.ulvo_session_ownership.json` and `.ulvo_session.json` (`status = "Materializing"`, `owner_pid`, `owner_pid_creation_time`).
- `ulvo session prune` reclaims ONLY sessions with valid ownership metadata whose owner process is provably dead (including PID-reuse protection via creation timestamps).
- Metadata-less, corrupted, reparse-point, or unrecognized directories are NEVER deleted automatically by age or naming; they are preserved for explicit operator-reviewed reclamation.