# ULVO Diagnostic Data Inventory

## Strict Allowlist Schema (`schema_version = 1`)
Unknown fields are rejected at both client serialization and ingestion validation.

### `basic` Level Fields
| Field | Type | Purpose |
|---|---|---|
| `schema_version` | `u32` (1) | Schema compatibility |
| `product` | `"ulvo"` | Product discriminator |
| `policy_version` | `string` | Consent policy version binding |
| `event` | enum | Generic operation/update identifier (`software_updated`, `update_failed`, `migration_completed`, `migration_failed`, `runtime_materialized`, `resource_acquired`, `session_cleaned`, `reclamation_applied`, `operation_completed`) |
| `product_version` | semver string | Installed ULVO version |
| `previous_version` | optional semver | Previous version after update |
| `platform` | enum (`windows`, `linux`, `macos`) | OS family |
| `architecture` | enum (`x86_64`, `aarch64`) | CPU architecture |
| `runtime_ecosystem` | optional enum | Ecosystem family (e.g., `python`, `node`) |
| `runtime_version` | optional string | Major.minor.patch runtime version |
| `outcome` | enum (`success`, `failed`, `blocked`, `cancelled`) | Generic result |
| `error_category` | optional enum | Generic error taxonomy code (never raw stderr) |
| `materialization_duration_ms` | optional `u64` | Materialization latency |
| `acquisition_duration_ms` | optional `u64` | Resource acquisition latency |
| `cleanup_outcome` | optional enum | Session cleanup result |
| `storage_bytes_total` | optional `u64` | Aggregate vault storage bytes |
| `reclaimed_bytes_total` | optional `u64` | Aggregate reclaimed bytes |

### `extended` Level Additional Fields
- `sanitized_diagnostic_code`: optional enum/code from bounded application diagnostic taxonomy
- `queue_retry_count`: optional `u32`

### Explicitly Excluded Data
Usernames, hostnames, project names, project file paths, source code, full CLI commands, command arguments, subprocess stdout/stderr, environment variables, API keys, tokens, passwords, credentials, dataset contents, private repo URLs, and crash dumps.
