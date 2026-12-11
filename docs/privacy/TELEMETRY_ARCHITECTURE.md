# ULVO Privacy-Preserving Telemetry Architecture & Threat Model

## Architecture
- Single authoritative policy file in ULVO's user config directory (outside project repos), shared by CLI, Desktop GUI, and agent interfaces.
- Fail-closed consent verification: missing, malformed, unknown level, or mismatched policy version resolves to `off`.
- Opportunistic bounded HTTPS flush with standard TLS verification (no background daemon, no Windows service, no blocking of short-lived CLI commands).
- Production endpoint is unset (`null`) by default until operator identity, privacy disclosures, and hosting infrastructure are finalized.

## Threat Model Summary
| Threat | Primary Mitigation | Secondary Mitigation |
|---|---|---|
| Credential / secret leakage | Strict typed allowlist (no free-form strings) | Secondary pattern/redaction guard rejecting key/token/path patterns |
| Proprietary source / path disclosure | Paths, commands, stdout/stderr absent from schema | Explicit path/URI rejection validator |
| Queue / disk bloat | Hard 1 MiB queue cap, 16 KiB event cap, 7-day TTL | Integrated with ULVO resource governance |
| Consent bypass / agent abuse | Authoritative policy file; agent interface is read-only for consent | Policy version gate requires renewed opt-in |
| Endpoint abuse / spoofed events | Server size/rate limits, strict schema validation, treat all events as untrusted | Authenticated developer analytics only; no embedded static client secrets |
| Cross-product correlation | No persistent cross-product ID; independent ULVO & UTAVO consent stores | Independent local queue paths |
