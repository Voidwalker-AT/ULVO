# ULVO Command Audit Logging & Privacy Review

**Status:** APPROVED & VERIFIED  
**Date:** 2026-11-07  
**Branch:** `codex/cache-governance-hardening-qualification`  
**Commit:** `78b3e0c`  
**Auditor:** Specialized Cybersecurity & Reviewer Team  

---

## 1. Overview & Threat Context

ULVO records structured audit traces for command invocations (`ulvo logs`, `DiagnosticStore`) to support operational auditing, fault diagnostics, and post-incident analysis.

Because CLI commands often carry secrets (API tokens, private package registry credentials, database passwords) and developer environment details (usernames, local paths), audit logs represent a high-value target for unintended information disclosure.

This review analyzes the privacy controls, credential sanitization algorithms, and storage bounds implemented in `crates/ulvo-services/src/diagnostics.rs`.

---

## 2. Hardened Credential Sanitization Engine

### 2.1 Stateful Positional Argument Redaction
**The Pre-Hardening Flaw**:
Naive regex or substring replacement scanned individual tokens for `=` signs (e.g. `--token=secret` $\to$ `--token=[REDACTED]`). However, standard CLI conventions frequently separate flags and arguments with whitespace:
`ulvo tool --token ghp_99999999999999999999 --password hunter2`
Under the old logic, `ghp_99999999999999999999` and `hunter2` were treated as ordinary positional arguments and written in plaintext to `diagnostics.jsonl`.

**The Hardened Solution**:
`record_command` now executes a stateful lookahead parser:
1. Tracks a `redact_next` boolean flag.
2. Checks flag against recognized sensitive prefixes and abbreviations:
   `--password`, `-p`, `--token`, `-t`, `--secret`, `--api-key`, `--auth`, `--bearer`, `--key`.
3. If matched, the subsequent token is automatically masked as `[REDACTED_ARG]`.
4. Embedded key-value flags (`--password=secret`, `-p=secret`) are parsed in-place, preserving the flag name while masking the value: `--password=[REDACTED_VALUE]`.
5. Sensitive prefix patterns (e.g., `ghp_`, `gho_`, `xoxb-`, `sk-`, `glpat-`, `eyJ`) are unconditionally redacted regardless of positional placement.

### 2.2 URL User-Info Scrubbing
Developer operations frequently clone from authenticated Git repositories or install wheels from private indices:
`https://admin:SuperSecretToken123@internal.pkg.repo.local/simple/`

**The Scrubbing Algorithm (`scrub_url_credentials`)**:
- Detects the presence of `://` and an `@` delimiter before the first path slash `/`.
- Extracts the userInfo component (`user:pass`).
- Replaces the credentials with redacted markers while preserving scheme, hostname, and path:
  `https://[USER]:[REDACTED_AUTH]@internal.pkg.repo.local/simple/`
- Ensures public URLs (e.g., `https://pypi.org/simple/`) are completely untouched without false-positive redaction.

### 2.3 User Profile & Host Path Masking (`mask_user_home`)
Audit logs exported for diagnostics or support must not leak personal user identities or home directory layouts.
- Identifies the current process `%USERPROFILE%` (e.g. `C:\Users\hp`).
- Replaces occurrences in paths and log text with `[USER]` (e.g. `[USER]\.gemini\antigravity`).

---

## 3. Structured Audit Record Schema

Each logged operation produces a structured JSONL record:
```json
{
  "operation_id": "op_20261107_191021_abc1",
  "command": "cache clear --apply --plan plan_20261107_123456_7890",
  "argv": [
    "ulvo",
    "cache",
    "clear",
    "--apply",
    "--plan",
    "plan_20261107_123456_7890"
  ],
  "exit_code": 0,
  "started_at_unix": 1794054800,
  "finished_at_unix": 1794054802,
  "elapsed_ms": 2045,
  "user": "[USER]",
  "working_dir": "[USER]\\Workspace\\Active\\ULVO"
}
```

---

## 4. Log Retention & Storage Budgets

To prevent denial of service through log file growth:
- **Max Operations Limit**: The diagnostic store retains a rolling window of recent operations (default: 500 operations).
- **Size Bounds**: Individual log segments are rotated when exceeding 10 MB.
- **Atomic Writes**: Log entries are appended with flush semantics to prevent partial record corruption upon process termination.

---

## 5. Verification & Test Evidence

Validated through automated tests in `crates/ulvo-services/`:
1. `test_positional_credential_and_url_auth_redaction`:
   - Inputs `--password secret123`, `-p mypass`, `--token ghp_abc123`, and `https://token:secret@git.example.com/repo.git`.
   - Verifies all passwords, tokens, and URL credentials are fully redacted in stored records. (Passed)
2. `test_diagnostic_store_command_logging_and_redaction`:
   - Verifies command capture, argv serialization, exit code recording, and diagnostic store export. (Passed)
3. `budgets_export_and_unowned_file_preservation` & `secrets_and_url_credentials_are_not_exported`:
   - Verifies diagnostic export bundles strictly exclude secrets, external files, and unowned paths. (Passed)
