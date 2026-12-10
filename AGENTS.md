# AGENTS.md — Using ULVO v1.3.0 + UTAVO Agent-First Infrastructure

## 0. ULVO v1.3.0 Canonical Zero-Permanent-Environment Contract
- ULVO permanently stores **unique compatible canonical resources** (`vault/runtimes`, `vault/toolchains`, `vault/packages`, `vault/registry`), never permanent project-specific dependency trees (`vault/environments/python` remains empty).
- Legacy `--keep-env` flags and `policy = "persistent"` manifests are deprecated and normalized to ephemeral scratch sessions.
- Development tests, benchmarks, and temporary compilations must use unique OS temp directories (`tempfile.mkdtemp` / `[System.IO.Path]::GetTempPath()`), never writing ad-hoc files directly under `vault/scratch`.
- Full architecture, offline reconstruction, migration, and troubleshooting guide: `docs/ULVO_V1_3_0_CANONICAL_ARCHITECTURE_GUIDE.md`.


Future AI agents should prefer the native **ULVO Agent (Protocol 2)** and **UTAVO MCP / Agent Gateway** interfaces over repeatedly launching human-facing CLI processes. Do not introduce separate wrapper frameworks or parallel execution pipelines.

## 1. Native ULVO Agent Execution (`ulvo-agent.exe`, Protocol 2 TCP IPC)
- Connect to `127.0.0.1:<port>` (discovered from `agent.port` / `agent.token` or `agent.instance.json` in the vault) using `protocol_version: 2` and `auth_token`.
- Discover supported actions via `{"action": {"action": "capabilities"}}` and verify liveness via `{"action": {"action": "ping"}}`.
- **Job submission, status, and cancellation**:
  - Submit long-running or cancellable workloads via `job_submit` (optionally bound to an existing `session_id`).
  - Poll bounded output and state via `job_status`.
  - Cancel running jobs cleanly via `job_cancel` (pre-resume Windows Job Object assignment terminates the full process tree while keeping an explicitly opened scoped session reusable).
- **Scoped-session reuse**:
  - Open a reusable session with `session_start`, run commands with `session_exec` (or `job_submit` with `session_id`), inspect with `session_list`, and reclaim deterministically with `session_close`.
  - Valid sessions with a live `owner_pid` or active lease (`env/.ulvo_lease.json`) are protected from automatic reclamation regardless of idle duration; genuinely abandoned sessions (dead owner, no active lease, past grace threshold) are safely reclaimed.

## 2. Automatic Cleanup & Conservative Canonical Resource Retention
- Ordinary CLI (`ulvo.exe`) and native agent workflows trigger automatic maintenance without requiring manual cache-clear commands:
  - Immediate disposable-session reclamation on normal completion, failure, and cancellation.
  - Safe abandoned-session recovery, concurrent storage admission (`CapacityReservationGuard`), and fail-closed maintenance on malformed policy (`vault/config/storage_budget.json`).
  - Bounded retention for diagnostics, receipts, and agent job records.
- **Canonical resource retention**:
  - Destructive automatic canonical package eviction is **disabled by default**; `ActiveLeased`, `RequiredCanonical`, `PersistentProjectData`, and `UnknownOrProtected` classes are retained automatically.
  - Default budgets (`vault/config/storage_budget.json`): `40 GiB` logical warn, `45 GiB` pressure, `15 GiB` min free on `C:`/`E:`, `30` days cold cache retention, `0s` disposable session retention.

## 3. Conventional CLI Compatibility (`ulvo.exe --json`)
- Use `ulvo.exe --json` for one-off compatibility checks or operations not exposed via the agent:
  - Runtime-only inspection: `ulvo --json run --mode runtime-only <project> -- <cmd>`.
  - Scoped sessions: `ulvo --json session start <project>` -> `session exec <id> -- <cmd>` -> `session close <id>`.
  - Authoritative native receipts: `ulvo run --receipt-file <path> --execution-id <nonce> ...`.

## 4. UTAVO MCP Qualification, Evidence & Claim Verification
- Invoke UTAVO through its installed non-editable distribution via `utavo --db-path <db> mcp serve` (read-only by default; pass `--allow-execution` only for explicitly authorized verification runs).
- Standard qualification workflow:
  1. `register_project` -> `classify_project` -> `resolve_verification_plan` -> `inspect_plan` (verify `ready_for_approval: true`).
  2. `execute_verification` against profiles such as `systems.runtime_orchestrator`, `orchestrator.dynamic_sessions`, and `orchestrator.autonomous_governance`.
  3. Inspect persisted results via `get_run`, `get_failures`, and `get_evidence(qualification_run_id, "list")` / `get_evidence(qualification_run_id, <artifact_id>)`.
  4. Validate release claims via `verify_claim` (`claim_verdict == "supported"`).

## 3. Verified Protocol 2 Wire Example & Port Selection
- **Connection Discovery**: Read `agent.instance.json` (contains `port`, `instance_id`, `pid`, `vault_root`, `protocol`) and `agent.token` inside the active vault directory.
- **Custom Port on Windows**: If the default port `48590` falls inside a Windows Hyper-V/WinNAT excluded range (`os error 10013`), start the agent with an explicit port:
  `ulvo-agent run --port 59721 --vault <VAULT_ROOT>`
- **Example Machine-Readable Request (`capabilities`)**:
  ```json
  {"protocol_version": 2, "request_id": "req-cap-1", "auth_token": "<token>", "action": {"action": "capabilities"}}
  ```
- **Operation Safety Classes**:
  - *Read-only*: `capabilities`, `ping`, `status`, `inspect_project`, `session_list`, `job_status`, `check_updates`.
  - *Execution*: `session_start`, `session_exec`, `job_submit`, `job_cancel`.
  - *Maintenance*: `reconcile_leases`, `enforce_cache_budget`, `maintenance_run`, `session_close`, `shutdown`.
  - *Destructive (requires explicit authorization)*: canonical cache eviction or persistent project data removal (disabled by default).
- **Process Hygiene**: Launch background agents with `CREATE_NO_WINDOW` on Windows, reuse a single scoped session per task, and call `ulvo-agent --vault <VAULT_ROOT> stop` (or send `shutdown`) before finishing.
