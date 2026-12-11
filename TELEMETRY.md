# ULVO Optional Diagnostic Reporting & Telemetry

ULVO is **local-first** and ships with optional diagnostic reporting **`off` by default**.

- **Zero network traffic before consent:** When set to `off`, ULVO creates no telemetry queue and makes zero telemetry network requests.
- **Independent consent:** ULVO telemetry settings are stored independently from UTAVO and never altered by updates or automated agents.
- **CLI controls:**
  - `ulvo telemetry status [--json]`
  - `ulvo telemetry enable --level basic|extended`
  - `ulvo telemetry disable`
  - `ulvo telemetry preview [--json]`
  - `ulvo telemetry export --output <path>`
  - `ulvo telemetry clear`
- **Desktop GUI controls:** `Settings -> Privacy & Diagnostics` and optional first-run preference screen (defaulting to Disabled).
- **Detailed specifications:**
  - [`docs/privacy/DATA_INVENTORY.md`](./docs/privacy/DATA_INVENTORY.md)
  - [`docs/privacy/RETENTION_POLICY.md`](./docs/privacy/RETENTION_POLICY.md)
  - [`docs/privacy/TELEMETRY_ARCHITECTURE.md`](./docs/privacy/TELEMETRY_ARCHITECTURE.md)
  - [`docs/privacy/USER_CONTROLS.md`](./docs/privacy/USER_CONTROLS.md)
