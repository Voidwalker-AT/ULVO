# ULVO Diagnostic Retention Policy

- **Local Queue Limits:** Maximum `1 MiB` total per product, maximum `16 KiB` per event, maximum event age `7 days`, bounded retry count (`3`), bounded batch size (`25`). Expired local events are automatically pruned.
- **Disabling Reporting:** Immediately clears all unsent local queued events.
- **Server-Side Raw Event Retention:** Target `30 days` enforced by automated server purge jobs (`DELETE FROM telemetry_events WHERE received_at < cutoff`). Currently **not deployed** in production; verified against the local reference ingestion service only.
- **Aggregate Metrics:** Non-linkable aggregate counts (e.g., version totals, error category counts) may be retained after raw events expire.
