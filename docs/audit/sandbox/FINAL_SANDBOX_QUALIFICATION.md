# ULVO CLI Terminal Modernization — Final Sandbox Qualification Report

**Milestone:** Realistic Sandbox Deployment, Visual Qualification & MCP Audit  
**Date:** 2026-11-08  
**Repository:** `E:\Workspace\Active\ULVO`  
**Git Branch:** `codex/powershell-terminal-rendering-ansi-unicode`  
**Git Commit:** `fdc288dc1e16f393e1577ff43d574e4c965c490a`  
**Sandbox Root:** `E:\Workspace\Active\ULVO\target\sandbox-cli-acceptance-20261108`  
**Candidate Binary:** `target\release\ulvo.exe`  
**Candidate SHA-256:** `310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4`  

---

## 1. Executive Summary & Qualification Gate Verdict

**FINAL VERDICT: FULLY QUALIFIED FOR OPERATOR APPROVAL**  
*(Live Global Deployment has NOT been executed. The production installation remains 100% untouched awaiting human operator authorization).*

Under strict engineering governance and pair programming rules, this mission performed a realistic, comprehensive sandbox deployment and behavioral qualification of the ULVO modern CLI candidate.

Key qualification milestones achieved:
1. **Reconciled MCP Inventory:** Audited 22 tool directories across the host, reconciling 19 unique servers and 15 session-registered servers. Proved conclusively that REA MCP native UI tools are macOS Mach-O specific and cannot capture arbitrary Windows console windows.
2. **Specialist Separation of Duties:** Configured and dispatched the `Application Tester` subagent for independent CLI execution, stdout/stderr validation, exit code checks, and JSON schema verification; utilized native Windows `.NET` desktop window capture (`System.Drawing.Graphics::CopyFromScreen` + Win32 `OpenInputDesktop`) for genuine visual inspection.
3. **Rigorous Sandbox Isolation:** Constructed an isolated sandbox on NTFS volume `E:\` with isolated config (`preferences.json`) and vault registries (`projects.json`, `vault_registry.json`). Zero agent daemons were spawned, and all fallback paths were strictly bound to sandbox directories.
4. **End-to-End Pilot Deployment & Safe Rollback:** Verified the deployment engine's automatic safe rollback when acceptance conditions are not satisfied, restoring the original installed CLI atomically.
5. **Full CLI Matrix Acceptance (100% Pass):** Executed 16 core commands in both Windows PowerShell 5.1 and PowerShell 7 (32 executions total), achieving 100% exit code 0, clean ANSI color handling (32 escapes on `--color=always`, 0 on `--no-color` / `--json`), perfect column wrapping across 60, 80, 100, and 120 columns, and strict `NO_COLOR` precedence.
6. **10 Genuine Native Desktop Screenshots:** Captured 10 real application window screenshots across Windows PowerShell 5.1 (ConsoleHost), PowerShell 7 (ConsoleHost), and Windows Terminal (`wt.exe`), cataloged with complete cryptographic provenance in `SCREENSHOT_MANIFEST.json`.
7. **Negative Controls & Robustness:** Verified 4 negative control scenarios demonstrating that stale plans, tampered candidates, tampered staging files, and unauthorized recovery or rollback operations are strictly rejected.
8. **Sub-20ms Interactive Latency:** Benchmarked interactive performance across 8 operations, demonstrating cold startup of 19.0 ms, warm startup of 15.8 ms, and sub-20ms execution across dashboard, help, status, and cache commands.
9. **Idempotent Reversibility:** Rolled back the sandbox deployment back to the original installed CLI (`ae113bb2...`), verified candidate artifact preservation, and confirmed repeated rollback idempotency.
10. **Absolute Zero Live Mutation:** Verified that `bin\ulvo.exe` (`ae113bb2...`), `bin\ulvo-agent.exe` (`41154819...`), `vault\bin\ulvo.exe` (`aaec8149...`), and the production journal `tx_20261108_f0caffd7` remain completely untouched.

---

## 2. Cryptographic Baseline & Workspace State

| Asset | Path | Role | Cryptographic SHA-256 | State |
| :--- | :--- | :--- | :--- | :--- |
| **Qualified Candidate** | `target\release\ulvo.exe` | Presentation Candidate | `310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4` | **QUALIFIED** |
| **Live Installed CLI** | `bin\ulvo.exe` | Production Target | `ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b` | **UNTOUCHED** |
| **Live Installed Agent** | `bin\ulvo-agent.exe` | Daemon Executable | `41154819ab79ded350bc9aae93bf761001262efaf623614a25ee29a87fe88f00` | **UNTOUCHED** |
| **Workstation Vault CLI** | `vault\bin\ulvo.exe` | Internal Vault CLI | `aaec8149121809b329fce0249e1a9bba4e479496c6ba4f3f22d9f802769c7d2d` | **UNTOUCHED** |
| **Production Journal** | `docs\audit\deployment_journal_cli_presentation_20261108.json` | Live Transaction Record | `tx_20261108_f0caffd7` | **READY_FOR_OPERATOR_APPROVAL** |

---

## 3. Deliverables Inventory

All 9 audit artifacts have been authored and verified in `docs/audit/sandbox/`:

1. `docs/audit/sandbox/MCP_CAPABILITY_INVENTORY.md` — Complete audit of host MCP tools and analysis of REA Mach-O UI boundaries.
2. `docs/audit/sandbox/APPLICATION_TESTER_ASSESSMENT.md` — Specialist boundaries and subagent separation of duties.
3. `docs/audit/sandbox/SANDBOX_DEPLOYMENT_REPORT.md` — Step-by-step sandbox deployment log, pilot auto-rollback, and transaction states.
4. `docs/audit/sandbox/TERMINAL_VISUAL_ACCEPTANCE.md` — Visual presentation evaluation across PS 5.1, PS 7, and Windows Terminal.
5. `docs/audit/sandbox/SCREENSHOT_MANIFEST.json` — Cryptographic provenance manifest for all 10 desktop window screenshots.
6. `docs/audit/sandbox/CLI_PERFORMANCE_REPORT.md` — High-resolution latency benchmarks and memory footprint analysis.
7. `docs/audit/sandbox/NEGATIVE_CONTROLS_RESULTS.json` — Evidence and logs for 4 negative control security invariants.
8. `docs/audit/sandbox/SANDBOX_ROLLBACK_REPORT.md` — Reversibility, candidate preservation, and rollback idempotency.
9. `docs/audit/sandbox/VERIFICATION_MATRIX.json` — Consolidated machine-readable matrix of all acceptance criteria.

In addition, 113 raw execution logs are archived in:
`target/sandbox-cli-acceptance-20261108/evidence/logs/`

And 10 genuine desktop window screenshots are saved in:
`target/sandbox-cli-acceptance-20261108/evidence/screenshots/`

---

## 4. Final Recommendation & Deployment Gate

The qualified CLI presentation candidate (`310153fc...`) has completed all necessary pre-deployment verifications in a realistic, isolated sandbox environment.

The deployment script `scripts/deploy_ulvo_cli_safe.ps1` and production plan `tx_20261108_f0caffd7` are verified to be safe, reversible, and fully idempotent.

**Next Action:** Await explicit human operator instruction to execute:
```powershell
pwsh -File scripts\deploy_ulvo_cli_safe.ps1 -Apply -TransactionId tx_20261108_f0caffd7
```
