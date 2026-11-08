# Application Tester Subagent Assessment

**Audit Date:** 2026-11-08  
**Definition Source:** [`C:\Users\hp\.gemini\config\agents\application-tester.md`](file:///C:/Users/hp/.gemini/config/agents/application-tester.md)  
**Role:** Application Behavior and Regression Specialist  
**Auditor:** Orchestrator  

---

## 1. Subagent Specification & Capabilities

### Declared Metadata & Tools:
- **Tools Granted:**
  - `view_file` (Read-only file inspection)
  - `run_command` (Shell command execution in workspace)
  - `grep_search` (Regex text search across workspace)
  - `find_by_name` (Filename lookup)
  - `write_to_file` (File creation/writing strictly within ticket-assigned output directory)
- **Primary Mission:**
  > *"Verifies supported UI/CLI flows in explicitly scoped disposable fixtures and reports observed effects with raw evidence... For CLI work, retain exact argv/CWD, stdout/stderr, exit status, expected effects and generated artifact identities."*

---

## 2. Capability & Boundary Evaluation

| Dimension | Supported? | Evidence / Operational Constraint |
|:---|:---:|:---|
| **Independent CLI Command Execution** | **YES** | Primary design pattern: executes target executable with assigned argv/flags via `run_command` in disposable fixture directory. |
| **Stdout / Stderr Separation & Logging** | **YES** | Captures distinct stdout and stderr streams and records raw text receipts without truncation. |
| **Exit Status & Assertion Verification** | **YES** | Evaluates `$LASTEXITCODE` / process exit status against expected behavioral invariants. |
| **Disposable Fixture Safety** | **YES** | Strictly restricted from mutating global installation or live databases. Operates exclusively in ticket output directory. |
| **Native Windows GUI Desktop Capture** | **NO (Native Tools)** | Does not possess dedicated MCP GUI automation tools. However, can invoke designated PowerShell screen-capture scripts via `run_command`. |
| **Visual Rendering Evaluation** | **PARTIAL** | Can verify ANSI escape codes, Unicode bytes, and formatting alignment in raw terminal text streams, but cannot evaluate human perceptual aesthetics directly without helper captures. |

---

## 3. Assignment of Responsibilities

In strict accordance with the user's instructions:
1. **Application Tester Subagent:**
   - Assigned the **independent CLI command execution**, stdout/stderr separation, exit code verification, and behavioral checks across all 16 required commands in the sandbox environment.
   - Operates strictly against the sandbox fixture (`E:\Workspace\Active\ULVO\target\sandbox-cli-acceptance-20261108\bin\ulvo.exe`).
   - Generates raw stdout/stderr receipts and behavioral status tables (`VERIFIED`, `PARTIALLY_VERIFIED`, `BLOCKED`).
2. **Native Capture Adapter (`scripts/capture_terminal_window.ps1`):**
   - Handles genuine visual observation of the running terminal window (`conhost.exe`, `pwsh.exe`, `wt.exe`) using `.NET` `Graphics::CopyFromScreen` with bounded window rectangles.
   - Records cryptographic SHA-256 provenance in `SCREENSHOT_MANIFEST.json`.
3. **Independent Reviewer Subagent:**
   - Independently audits the resulting logs, hashes, process quiescence, and baseline invariants to ensure separation of duties and zero worker self-promotion.
