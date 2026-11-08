# MCP Server & Tool Capability Inventory

**Audit Date:** 2026-11-08  
**Scope:** Antigravity Environment MCP Server Discovery & Desktop/CLI Testing Applicability  
**Auditor:** Orchestrator / Verification Reviewer  
**Total Configured Directories on Disk:** 22 directories in `C:\Users\hp\.gemini\antigravity\mcp`  
**Total Unique Logical Servers on Disk:** 19 servers (with 3 alias directory pairings)  
**Total Connected / Registered in Session (`<mcp_servers>`):** 15 servers  
**Direct Relevance to Local Windows Desktop / Terminal Testing:** 0 (requires native Windows desktop capture adapter)  

---

## 1. Inventory Summary & Taxonomy

To ensure complete clarity and precision, MCP servers are categorized across four distinct dimensions:
1. **Configured on Disk:** Directory with JSON tool schemas exists in `C:\Users\hp\.gemini\antigravity\mcp`.
2. **Connected in Session:** Listed in the current conversation runtime's `<mcp_servers>` manifest.
3. **Callable:** Can be invoked directly via `call_mcp_tool`.
4. **Relevant to CLI/Desktop Testing:** Has tools that can launch, observe, interact with, or capture local Windows terminal processes.

| # | MCP Server Name | Configured on Disk | Connected in Session | Callable via `call_mcp_tool` | Tool Count | Primary Domain | Local Windows Desktop / Terminal Capability | Assessment for ULVO Mission |
|:---:|:---|:---:|:---:|:---:|:---:|:---|:---|:---|
| 1 | **StitchMCP** | Yes | Yes | Yes | 16 | UI Design System | Web / Design System artifacts only | **Not Applicable** (no local terminal interaction) |
| 2 | **android-management-api** | Yes | Yes | Yes | 9 | Mobile Device Mgmt | Android enterprise policies/devices | **Not Applicable** (mobile device management only) |
| 3 | **chrome-devtools-mcp** | Yes | Yes | Yes | 32 | Browser Automation | Chrome DevTools protocol (web pages) | **Not Applicable** (browser-only; cannot inspect native Win32/Console windows) |
| 4 | **cloudrun** | Yes | Yes | Yes | 8 | Cloud Deployment | GCP Cloud Run service management | **Not Applicable** (remote cloud deployment only) |
| 5 | **data-agent-kit** | Yes | No | No | 4 | Data Platform | GCP editor context & templates | **Not Applicable** (unregistered in session; GCP templates) |
| 6 | **gemini-api-docs** / **gemini-api_gemini-api-docs** | Yes (Aliased) | Yes | Yes | 2 | API Documentation | Gemini API documentation search | **Not Applicable** (documentation retrieval only) |
| 7 | **github-mcp-server** | Yes | Yes | Yes | 44 | Git / GitHub API | GitHub issues, PRs, commits, branches | **Not Applicable** (remote GitHub operations; live deployment is local) |
| 8 | **google-developer-knowledge** / **google-developer-knowledge_google-developer-knowledge** | Yes (Aliased) | Yes | Yes | 3 | Developer Knowledge | Knowledge base question answering | **Not Applicable** (knowledge base search only) |
| 9 | **lovable** | Yes | Yes | Yes | 42 | Full-Stack Web Dev | Lovable platform app generation | **Not Applicable** (remote cloud app platform) |
| 10 | **mobbin** / **mobbin_mobbin** | Yes (Aliased) | Yes | Yes | 8 | Mobile UI Design | Mobile UI flow and screen catalog | **Not Applicable** (curated mobile app reference library) |
| 11 | **mongodb-atlas_mongodb-atlas** | Yes | Yes | Yes | 42 | Database Management | MongoDB Atlas clusters & queries | **Not Applicable** (database management only) |
| 12 | **notebooks** | Yes | No | No | 11 | Data Science | Jupyter notebook manipulation | **Not Applicable** (unregistered; notebook cells only) |
| 13 | **notion_notion** | Yes | Yes | Yes | 77 | Productivity / Wiki | Notion pages, databases, calendars | **Not Applicable** (Notion workspace integration only) |
| 14 | **rea** | Yes | Yes | Yes | 207 | Reverse Engineering | Binary analysis, Frida, GDB, Rizin | **Partially Examined — Insufficient** (see Section 2) |
| 15 | **science_biomolecular_structure_viewer_mcp** | Yes | Yes | Yes | 9 | Scientific Viewer | 3D Mol* protein structure rendering | **Not Applicable** (biomolecular 3D rendering) |
| 16 | **supabase_mcp** | Yes | Yes | Yes | 30 | Cloud Database | Supabase backend & migrations | **Not Applicable** (cloud PostgreSQL backend) |
| 17 | **vertex-ai-search** | Yes | No | No | 3 | Cloud Search | GCP Vertex AI enterprise search | **Not Applicable** (unregistered; cloud search) |
| 18 | **visualization** | Yes | No | No | 1 | Data Visualization | HTML/SVG chart rendering | **Not Applicable** (unregistered; data chart generator) |
| 19 | **x64dbg** | Yes | No | No | 80 | Binary Debugger | Dynamic x64dbg debugger control | **Not Applicable** (unregistered; low-level assembly debugging) |

---

## 2. In-Depth Analysis of REA Native UI Capabilities

The `rea` server defines three native UI tools:
- `observe_native_ui`
- `capture_native_ui_scenario`
- `trace_native_ui_action`

### Schema & Target Boundary Inspection:
1. **Target Architecture Restriction:**
   The tool schema for `observe_native_ui` explicitly states:
   > *"Observe an already-running native app by PID and window ID, bound to the active Mach-O target. Captures a bounded accessibility tree and selected-window screenshot; OS permission denial fails without broad capture or target launch."*
2. **Platform Incompatibility:**
   These tools rely on Apple macOS Accessibility APIs (`AXValue`, Mach-O binary sessions, and macOS `window_id`). They do not implement Windows Win32 UI Automation (`UIAutomationCore.dll`) or Windows Console Window handle (`HWND`) capture.
3. **Conclusion on REA:**
   REA cannot be used to capture or automate Windows ConsoleHost (`conhost.exe`) or Windows Terminal (`WindowsTerminal.exe` / `wt.exe`). Any attempt to invoke `observe_native_ui` on a Win32 PID on volume `E:` will fail or produce undefined target errors.

---

## 3. Verified Desktop & Visual Observation Solution

Since no configured MCP server supports local Windows Win32 terminal capture, the mission utilizes an authenticated, native Windows solution:
- **Capturing Mechanism:** Dedicated Windows PowerShell adapter script (`scripts/capture_terminal_window.ps1`) executing `.NET` `System.Drawing.Graphics::CopyFromScreen` with Win32 `user32.dll::GetWindowRect` targeting the real running terminal process window.
- **Genuine Desktop Provenance:** Every screenshot captures the exact pixels of the live active window, logging window title, PID, process path, timestamp, and SHA-256 digest to `SCREENSHOT_MANIFEST.json`.
- **Zero Mocking:** No HTML, SVG, PIL, or text-to-image mockups are used.
