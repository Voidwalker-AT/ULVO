# AGENTS.md — Using ULVO Agent-First Infrastructure

## Primary Interfaces
1. **ULVO Agent (`ulvo-agent.exe`, Protocol 2 TCP IPC)**:
   - Connect to `127.0.0.1:<port>` (from `agent.instance.json`) with `auth_token`, `expected_instance`, `protocol_version: 2`, and `request_id`.
   - Discover implemented actions via `{"action": {"action": "capabilities"}}`.
   - Session & project ops: `inspect_project`, `session_start`, `session_exec`, `session_list`, `session_close`, `maintenance_run`.
   - Async jobs: `job_submit` -> `job_status` (bounded output) -> `job_cancel`.
2. **ULVO CLI (`ulvo.exe --json`)**:
   - Runtime-only inspection: `ulvo --json run --mode runtime-only <project> -- <cmd>` (skips dependency materialization).
   - Scoped session reuse: `ulvo --json session start <project>` -> `session exec <id> -- <cmd>` -> `session close <id>`.
   - Authoritative receipts: `ulvo run --receipt-file <path> --execution-id <nonce> ...`.
3. **Retention Classes (A–H) & Storage Budgets**:
   - Defaults (`vault/config/storage_budget.json`): `40 GiB` logical warn, `45 GiB` pressure, `15 GiB` min free on `C:`/`E:`, `30` days cold cache retention, `0s` disposable session retention.
   - `ActiveLeased`, `RequiredCanonical`, `PersistentProjectData`, and `UnknownOrProtected` are never auto-evicted.
