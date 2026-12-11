# ULVO Privacy Policy

**Policy Version:** `ulvo-privacy-v1.0`
**Product:** ULVO (Universal Local Virtualization & Orchestration)

> **Important Status Notice:** ULVO operates **100% locally by default** with optional diagnostic reporting set to **`off`**. No production telemetry ingestion server is currently deployed, and ULVO ships with transmission disabled unless explicitly configured by the user. Before any production telemetry endpoint is activated, the `[PENDING OPERATOR PUBLICATION DETAIL]` fields below must be completed and verified.

## 1. Local-First Operation
ULVO does not require user accounts, cloud sign-in, or telemetry to function. All runtime discovery, vault management, execution, and reclamation features operate locally on your workstation.

## 2. Responsible Operator & Contact Information
- **Project Maintainer:** Voidwalker-AT (`https://github.com/Voidwalker-AT/ULVO`)
- **Legal Entity / Data Fiduciary / Controller:** *[PENDING OPERATOR PUBLICATION DETAIL — required before live telemetry deployment]*
- **Privacy Contact Email & Postal Address:** *[PENDING OPERATOR PUBLICATION DETAIL — required before live telemetry deployment]*
- **Production Hosting Provider & Jurisdiction:** *[PENDING OPERATOR PUBLICATION DETAIL — not yet deployed]*

## 3. Optional Diagnostic Reporting Levels
ULVO supports three reporting levels (default: `off`), independent of UTAVO or any other tool:
- **`off` (Default):** Zero optional diagnostic events are collected, queued, or transmitted.
- **`basic`:** Collects only strict allowlisted operational metrics (product version, previous version after update, OS family, CPU architecture, runtime ecosystem/version, generic operation ID, generic outcome, generic error category, materialization/acquisition durations, cleanup outcome, and aggregate storage/reclamation counts).
- **`extended`:** Includes `basic` fields plus explicitly documented sanitized application-level diagnostic categories.

Manual diagnostic report export (`ulvo telemetry export`) is a separate local workflow that never transmits automatically and requires explicit inspection and bundle-bound approval before any submission.

## 4. Data Strictly Excluded from Automatic Reporting
ULVO uses **data minimization via strict typed allowlists** as its primary defense (rejecting unknown fields), backed by secondary redaction. ULVO **never** automatically collects usernames, hostnames, project names, project paths, source code, full commands, command arguments, subprocess stdout/stderr, environment variables, API keys, tokens, credentials, dataset contents, private repository URLs, or crash memory dumps. See [`docs/privacy/DATA_INVENTORY.md`](./docs/privacy/DATA_INVENTORY.md).

## 5. Anonymity vs. Pseudonymity
ULVO does not generate a persistent cross-product tracking identifier. However, individual diagnostic event payloads and standard HTTPS network transport metadata (such as transient IP addresses in reverse-proxy access logs, if a hosted endpoint is deployed) may be considered **pseudonymous** rather than strictly anonymous under privacy laws such as India's Digital Personal Data Protection Act, 2023 (DPDP Act) or the EU GDPR. Only aggregated counts derived after raw-event expiration are treated as anonymous aggregate statistics.

## 6. Consent & Withdrawal
- Consent is **never** preselected, inferred from installation, inferred from licence acceptance, inferred from updates, or shared with UTAVO.
- You can inspect, change, preview, clear, or disable reporting at any time via `ulvo telemetry ...` CLI commands or `Settings -> Privacy & Diagnostics` in ULVO Desktop.
- Disabling telemetry immediately halts collection and transmission and clears unsent local queued events.
- Material expansion of collected categories increments the policy version and fails closed until renewed consent is granted.

## 7. Retention, Security Safeguards & User Rights
- **Local Queue:** Bounded to <= 1 MiB, <= 16 KiB per event, and <= 7 days maximum age, stored outside project source directories.
- **Server Retention Target:** When a production ingestion service is deployed, raw diagnostic events will be automatically purged after **30 days** via enforced retention jobs (see [`docs/privacy/RETENTION_POLICY.md`](./docs/privacy/RETENTION_POLICY.md)). Because no production server is currently live, no server-side user telemetry is currently stored.
- **Transport Security:** Production transmission requires HTTPS with standard TLS certificate validation; invalid certificates fail closed.
- **Applicable Rights:** Depending on your jurisdiction (including India's DPDP Act, 2023, EU/UK GDPR, and US state privacy laws), you may have rights to access, correction, erasure, consent withdrawal, and grievance redressal. Notice: publishing this policy alone does not constitute formal legal certification of regulatory compliance.
