# ULVO Quick Start Guide

## 1. Verify Installation & Vault Health

```powershell
ulvo --version
ulvo doctor
```

Confirm that `ulvo.exe` resolves your canonical `ULVO_VAULT_ROOT` and reports healthy runtimes and storage layout.

## 2. Run an Isolated Command Without Creating a Repo `.venv`

```powershell
ulvo exec -- uv run --offline --with pydantic python -c "import pydantic; print(pydantic.__version__)"
```

ULVO executes the command against the canonical cache and automatically reclaims temporary session scratch files when the command exits (whether exit code is `0` or non-zero).

## 3. Reuse One Session Across Multiple Commands

When running a sequence of related build or test steps, open a scoped session so dependencies are materialized once:

```powershell
ulvo session start --name build-check
ulvo session exec --name build-check -- python --version
ulvo session exec --name build-check -- pytest -q
ulvo session close --name build-check
```

## 4. Inspect Locally Cached Packages & Hardware Variants

```powershell
ulvo catalog search pytorch --json
ulvo catalog search torch==9.9.9 --json
ulvo catalog search numpy --json
```

Exact-version queries (`==`) report `not_installed` / `available_remotely` if that exact version is absent, even when other versions of the package are cached locally.

## 5. Run Maintenance & Lease Reconciliation

```powershell
ulvo gc --dry-run
```

ULVO uses fail-closed Retention Classes (`A–H`) so active sessions, canonical caches, and unknown files are never deleted.
