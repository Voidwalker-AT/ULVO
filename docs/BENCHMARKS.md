# ULVO Benchmarks & Verification Evidence (`v1.4.0`)

All figures below come directly from recorded local verification runs on Windows x64 (`x86_64`). No metrics are extrapolated or estimated.

## 1. Rust Workspace Test Suite

- **Full workspace regression**: `393` passed, `0` failed, `4` ignored (`264.05s`).
- **Catalog inventory & honesty unit tests (`ulvo-services catalog::tests`)**: `6` passed, `0` failed (`0.07s`), verifying `metadata_validated` reporting (no false cryptographic integrity claim), exact-version non-match (`torch==9.9.9` -> `not_installed`), and duplicate cache-record counting.

## 2. Repeated Ephemeral Execution & Zero-Leak Cleanup

Measured on repeated offline dependency-bearing runs (`ulvo exec -- uv run --offline --with pydantic python -c ...`, resolving `pydantic 2.14.4`):

| Run | Exit Code | Wall Time | Residual Scratch Sessions |
| --- | --- | --- | --- |
| Run 1 | `0` | `1.00s` | `0` |
| Run 2 | `0` | `0.95s` | `0` |
| Run 3 | `0` | `0.68s` | `0` |
| Intentional Failure (`sys.exit(7)`) | `7` | — | `0` |

## 3. Anti-Bloat Stress Test

Under `5` repeated runs + `1` failing run + `2` concurrent runs:
- **Residual scratch entries after completion**: `0`
- **Unmanaged per-repository `.venv` directories created**: `0`

## 4. Multi-Version Canonical Vault Inventory (Observed Live)

ULVO's catalog accurately tracks concurrent versions, Python ABIs, and hardware accelerator builds inside one canonical vault:
- **PyTorch (`torch`)**: `8` distinct variants (`2.5.1+cu121`, `2.6.0+cu124`, `2.14.0+cu130`, `2.14.0`, `2.14.1`, `2.15.0` across `cp311`/`cp312`/`cp313`)
- **NumPy (`numpy`)**: `4` distinct versions (`2.2.6`, `2.4.6` [deduplicated with `duplicate_cache_records: 2`], `2.5.3`, `2.5.5`)
- **Pytest (`pytest`)**: `3` distinct versions (`8.4.2`, `9.1.1`, `9.2.0`)
