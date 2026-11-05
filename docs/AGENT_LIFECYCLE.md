# Agent lifecycle contract (Windows 11 x64 beta)

The CLI and agent must be built and qualified together. A compatible agent
publishes `agent.instance.json` last, after listener initialization and atomic
PID/actual-port publication. Protocol 2 binds a fresh, non-secret instance ID to
the PID, native creation time, executable path/file identity, vault path/file
identity and actual nonzero port. `agent.token` remains a separate credential.

The CLI verifies this evidence against the expected installation executable and
a retained Windows process handle. Before transmitting the token, it checks the
connected TCP flow's native owning PID; metadata and a response echo are not peer
proof. The client first sends only the public JSON opening byte (`{`); the action
and credential remain withheld until native ownership verification succeeds.
This avoids the observed pre-payload Windows TCP-table state ambiguity without
extending the caller's readiness/shutdown deadlines. It then requires operational
status for that same instance. Merely creating a process is not startup success.
The post-spawn readiness deadline remains 3500 ms. A failure returns an actionable
error and preserves diagnostics; an unverified process is not force-killed.

Shutdown validates the same native process lifetime, obtains authenticated status
and sends an instance-bound graceful request. Success requires observing that
handle terminate with exit code zero within the existing 3000 ms deadline. There
is no PID-file force-kill fallback. Failed authentication, malformed/stale metadata,
reused PIDs and inspection failures produce an uncertain/error state. Clients do
not erase PID/port publications or create credentials during status/shutdown.
Only the server holding its instance lock removes its unchanged publication.

Port zero is a bind request, never a usable published endpoint. Missing, malformed
or inconsistent PID/port/instance metadata does not fall back to port 48590.
Legacy agents without protocol-2 evidence fail explicitly; status alone does not
upgrade them. Startup can recover dead/abandoned publications only when the server
lock is free. A locked but unverifiable instance is left alone. Restart does not
ignore a failed shutdown of a verified live instance. Reconciliation does not fall
back to in-process reclamation after IPC/authentication failure.

Existing read-only diagnostic JSON fields remain; `state` distinguishes verified
running from uncertain. The diagnostic command can return a report successfully
while `is_running` is false; this is not a successful start or stop. New clients
bind each RPC to an expected instance and verify the reply. The server retains
the token-authenticated legacy request shape for older callers; only matched new
CLI/agent lifecycle guarantees are qualified. An unchanged older GUI retains its
own legacy client behavior and is outside this pair's native lifecycle guarantee.

The beta's retained-handle lifecycle proof is Windows-specific. Other platforms
fail closed where equivalent process evidence is unavailable; this change does
not claim Linux/macOS lifecycle qualification. No CIM reliability or environment
listing latency fix is claimed.

Deployment requires explicit human approval for a reviewed coordinated transaction
and rollback plan. An installer that swaps a whole directory is not a CLI/agent
pair updater for a checkout containing the live vault. Do not replace either
installed binary, stop a live installed agent, change PATH/registry or clean vault
resources merely to test a candidate.

## Reproducing the isolated security qualification

Use an existing Python with `psutil`; the harness does not install dependencies.
Build CLI/agent together with `cargo build --release --locked --offline -p ulvo-cli
-p ulvo-agent`. Build `tests/fixtures/agent_fault.rs` with the same managed `rustc`,
`--edition=2021 -L dependency=target/release/deps` and the exact release `.rlib`
paths supplied via `--extern ulvo_services=... --extern ulvo_adapters=...
--extern serde_json=...`; record those paths and hashes in the run evidence. This
helper refuses vaults without the harness's owned-fixture marker.

Run `python -B scripts/test-agent-lifecycle.py --cli <candidate-cli> --agent
<candidate-agent> --legacy-agent <copy-source-of-old-agent> --fault-helper
<built-helper> --out <fresh-private-evidence-directory>`. All inputs are copied
into fresh, marked fixture installations before execution. The existing legacy
agent is only a copy source. `scripts/test-agent-lifecycle.ps1` forwards these
explicit inputs to the same harness and refuses an existing evidence directory.

The harness records raw CLI responses, original native creation times and sentinel
survival. Intentional crash controls and exceptional fixture cleanup are guarded
by owned paths, native process handles, creation times and executable identities;
those test capabilities are absent from the product lifecycle code. A completed
passing run must have no unexpected survivors or exceptional cleanup. An altered
creation time is a deterministic reused-PID negative control, not a claim that the
Windows PID allocator was forced to recycle a particular PID.
