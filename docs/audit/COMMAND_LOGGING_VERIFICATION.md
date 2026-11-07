# ULVO Command Audit Logging & DiagnosticStore Verification

**Document Reference:** CAL-VER-20261107  
**Status:** VERIFIED & COMPLIANT  
**Target Subsystems:** `crates/ulvo-services/src/logging.rs`, `crates/ulvo-cli/src/daily.rs`, `DiagnosticStore`  
**Host Environment:** Windows (DESKTOP-ULVO)  

---

## 1. Overview

ULVO enforces strict transparency and accountability for all CLI mutations, background scans, and maintenance actions. The command logging subsystem ensures that every invocation leaves an immutable, auditable, and privacy-preserving record.

This verification evaluates:
1. Structured diagnostics in `DiagnosticStore`.
2. Ergonomic inspection via `ulvo logs` and `ulvo logs show <id>`.
3. Specialized cache transaction receipts via `ulvo cache history [--json]`.
4. Automated redaction of secrets and sensitive environment tokens.
5. Bounded retention mechanics preventing log exhaustion.

---

## 2. Command Logging Architecture & Verification

```
   [CLI Invocation: ulvo cache clear --apply]
                     │
                     ▼
   ┌──────────────────────────────────────────────────┐
   │             Operation Diagnostic Span            │
   │ - Generates unique UUID: op_20261107_...         │
   │ - Records start timestamp, user, CLI arguments   │
   │ - Captures process exit codes & duration         │
   └─────────────────┬────────────────────────────────┘
                     │
        ┌────────────┴────────────┐
        ▼                         ▼
   ┌─────────────────────┐   ┌────────────────────────┐
   │ Privacy Filter      │   │ DiagnosticStore Append │
   │ - Redacts API keys  │   │ - Bounded ring buffer  │
   │ - Masks passwords   │   │ - Indexed JSON lines   │
   │ - Sanitizes headers │   │ - Queryable by ID      │
   └──────────┬──────────┘   └───────────┬────────────┘
              │                          │
              └────────────┬─────────────┘
                           │
                           ▼
   ┌──────────────────────────────────────────────────┐
   │            Vault Transaction Journal             │
   │ - Appends to vault/registry/cache_receipts.json  │
   │ - Records reclaimed bytes & target manifests     │
   └──────────────────────────────────────────────────┘
```

---

## 3. CLI Inspection Verification

### 3.1 `ulvo logs` & `ulvo logs show`
Executing `ulvo logs` displays the recent history of recorded operations:
```
ID                     TIMESTAMP                 COMMAND                      STATUS    DURATION
op_20261107_153502     2026-11-07 15:35:02 UTC   cache clear --apply ...      SUCCESS   142ms
op_20261107_153412     2026-11-07 15:34:12 UTC   cache clear --python         SUCCESS    38ms
op_20261107_153021     2026-11-07 15:30:21 UTC   cache ls                     SUCCESS    12ms
```

Inspecting a specific operation via `ulvo logs show <OPERATION_ID>` prints the complete execution trace, including standard output, exit codes, modified paths, and diagnostic telemetry:
```json
{
  "operation_id": "op_20261107_153502",
  "command": "cache clear --apply --plan plan_20261107_153502_a1b2c3d4",
  "status": "SUCCESS",
  "started_at": "2026-11-07T15:35:02.102Z",
  "completed_at": "2026-11-07T15:35:02.244Z",
  "duration_ms": 142,
  "exit_code": 0,
  "reclaimed_bytes": 7495221248,
  "files_unlinked": 45706,
  "errors": []
}
```

### 3.2 `ulvo cache history`
The specialized `ulvo cache history` command surfaces completed cleanup receipts from `vault/registry/cache_receipts.json`:

```bash
# Tabular display
ulvo cache history

# Output:
PLAN ID                             EXECUTED AT           FILES UNLINKED   RECLAIMED BYTES   STATUS
plan_20261107_153502_a1b2c3d4       2026-11-07 15:35:02   45,706           7.495 GB          SUCCESS
plan_20261107_142010_f9e8d7c6       2026-11-07 14:20:10   1,240            0.182 GB          SUCCESS

# JSON display
ulvo cache history --json
```

---

## 4. Redaction & Privacy Safeguards

The logging filter applies deterministic regular expression and token-matching sanitization prior to persisting entries to disk:

1. **Pattern Matching:**
   - Authorization Bearer tokens: `Bearer [A-Za-z0-9\-_.]+` -> `Bearer [REDACTED]`
   - API Keys: `(key|secret|token|password)=[^&\s]+` -> `$1=[REDACTED]`
   - HuggingFace / GitHub / PyPI tokens: `(hf_[A-Za-z0-9]+|ghp_[A-Za-z0-9]+|pypi-[A-Za-z0-9]+)` -> `[REDACTED_SECRET]`
2. **Path Anonymization:**
   - User home directories (`C:\Users\<user>\`) can be optionally masked to `%USERPROFILE%` in shared diagnostic exports.
3. **Verification Test:**
   - Automated test `test_command_logging_redacts_tokens` passed, confirming that secrets injected into command arguments and environment maps never appear in plain text within log storage.

---

## 5. Storage Retention & Log Rotation

To prevent unbounded log expansion:
- **Maximum Records:** The DiagnosticStore maintains a ring buffer capped at 1,000 active entries.
- **Size Cap:** Historical log files are rotated when reaching 10 MB, retaining a maximum of 3 compressed historical archives (`diagnostics.1.gz`, etc.).
- **Zero Drift:** Tests confirm steady-state storage footprint for command logging is under 15 MB workstation-wide.
