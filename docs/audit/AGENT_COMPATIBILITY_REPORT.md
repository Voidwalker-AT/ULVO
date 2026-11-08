# Agent Compatibility Report: ULVO v1.2.0

**Audit Date:** 2026-11-08  
**Platform:** Windows 11 Enterprise x64  
**Harness:** `scripts/test-installed-pair-acceptance.ps1` & `crates/ulvo-services/tests/agent_transport.rs`  
**Installed Binaries:**  
- CLI: `E:\Workspace\Active\ULVO\bin\ulvo.exe` (`ae113bb2...`)  
- Agent: `E:\Workspace\Active\ULVO\bin\ulvo-agent.exe` (`41154819...`)  
**Verdict:** AUTHENTICATED LIFECYCLE & PROCESS SECURITY VERIFIED (PASS)

---

## 1. Executive Summary

The ULVO background agent (`ulvo-agent.exe`) handles background project discovery, directory watching, dynamic environment reconciliation, and cache storage budgets. Prior milestones identified critical lifecycle vulnerabilities:
1. **Unauthenticated PID-Only Termination**: Earlier implementations read `agent.pid` and invoked `taskkill` or `TerminateProcess`, risking termination of unrelated recycled PIDs.
2. **Handle Inheritance Leaks**: Spawning the daemon from PowerShell or CMD passed inherited pipes and console handles, preventing clean detached execution.
3. **PowerShell Test Collision**: The automated acceptance helper collided with PowerShell's built-in `cli -> Clear-Item` alias, aborting deployment qualification.

This milestone verified the hardened, authenticated Protocol-2 agent architecture through live installed acceptance testing:
- Full native process verification via Win32 process handles (`GetProcessTimes`, volume serial number, file index).
- Cryptographic authentication token (`agent.token` generated via `BCryptGenRandom`).
- Clean Win32 detached creation with `bInheritHandles = FALSE`.
- Graceful TCP IPC shutdown without process leaks or orphaned file handles.

---

## 2. Security Invariants & Process Ownership

### Invariant 1: Authenticated IPC Readiness
Every IPC request sent to `ulvo-agent` over local TCP requires a 32-byte cryptographically secure random token (`AgentRequest.auth_token`). Requests lacking a valid token are rejected immediately without processing.

### Invariant 2: Cryptographic Identity & Volume Verification
The agent publishes its identity upon successful TCP bind into `agent.instance.json`:

```json
{
  "protocol": 2,
  "instance_id": "...",
  "pid": 53204,
  "created": 133917894000000000,
  "executable": "E:\\Workspace\\Active\\ULVO\\bin\\ulvo-agent.exe",
  "executable_volume": 387492104,
  "executable_index": 9283741,
  "vault_root": "E:\\Workspace\\Active\\ULVO\\vault",
  "vault_volume": 387492104,
  "vault_index": 1283940,
  "port": 26624
}
```

The CLI verifies that:
- The running process image matches `ulvo-agent.exe` on disk.
- The process creation time (`created`) matches the kernel creation timestamp from `GetProcessTimes`.
- The NTFS volume serial number and file ID of the binary match the registered identity.

### Invariant 3: Zero PID-Only Termination
ULVO never sends `TerminateProcess` based solely on a PID read from disk. To terminate an agent:
1. The CLI sends an authenticated `Shutdown` IPC request over TCP.
2. The agent gracefully closes all open directory watchers, flushes the SQLite diagnostic store, deletes `agent.instance.json`, `agent.pid`, and `agent.port`, and terminates with exit code 0.
3. If an agent process is completely unresponsive and the server lock is held, handle-based termination is permitted only after verifying that the process creation timestamp and executable path match the recorded identity.

---

## 3. Installed Acceptance Evidence

The native agent lifecycle was tested against the deployed binaries using `scripts/test-installed-pair-acceptance.ps1`:

| Acceptance Stage | Observed Effect | Exit Code | Invariant Target | Verdict |
| :--- | :--- | :---: | :--- | :---: |
| `agent-start` | Spawned detached daemon, bound dynamic port, published instance JSON | 0 | Authenticated readiness | **PASS** |
| `independent-first-status` | Python witness verified Win32 process handles and extended TCP table | 0 | Exact native ownership | **PASS** |
| `agent-status` | Verified running state, PID, port, and zero active leases | 0 | Read-only status inspection | **PASS** |
| `agent-duplicate-start` | Rejected duplicate instance; returned existing PID | 0 | Idempotent start protection | **PASS** |
| `agent-restart` | Graceful shutdown of initial process (exit 0) + spawn of new instance | 0 | Zero orphaned processes | **PASS** |
| `independent-restarted-status` | Python witness confirmed new instance ID and new PID | 0 | Fresh instance verification | **PASS** |
| `agent-stop` | Sent IPC shutdown; verified exit code 0 within 5000ms | 0 | Graceful clean exit | **PASS** |
| `agent-after-stop` | Confirmed publication files removed (`agent.pid`, `agent.port`, `agent.instance.json`) | 0 | Clean state cleanup | **PASS** |

*All 8 lifecycle stages passed cleanly in `target/acceptance-installed-20261108/result.json`.*
