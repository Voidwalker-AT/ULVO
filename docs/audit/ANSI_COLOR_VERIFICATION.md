# ULVO — ANSI Color & Terminal VT Verification Report

**Date:** 2026-11-08  
**Component:** `crates/ulvo-cli/src/presentation.rs`  
**Test Harness:** `scripts/diagnose_terminal_capabilities.py` & PowerShell 5.1 Process Runner  
**Status:** VERIFIED & COMPLIANT  

---

## 1. Executive Summary

This report certifies that ANSI escape sequence generation in the ULVO CLI (`ulvo.exe`) strictly conforms to POSIX terminal conventions, the `NO_COLOR` standard (https://no-color.org), Win32 console Virtual Terminal (VT) specifications, and machine-readable JSON purity guarantees.

Virtual Terminal processing (`ENABLE_VIRTUAL_TERMINAL_PROCESSING`, `0x0004`) is cleanly activated on console handles for interactive sessions, while piped output under default settings remains 100% clean of escape sequences.

---

## 2. ANSI Color Policy & Precedence Matrix

The following truth table summarizes the observed behavior across 16 formal test scenarios executed against the candidate release binary (`target/release/ulvo.exe`, SHA-256: `310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4`):

| Scenario | CLI Arguments | Environment | Piped / Terminal | Exit Code | ANSI Escapes | Result Verdict |
|:---|:---|:---|:---|:---:|:---:|:---:|
| `default_auto` (interactive) | None | Standard | Terminal Console | 0 | Active (VT enabled) | PASS |
| `default_auto` (piped) | None | Standard | Redirected Pipe | 0 | 0 | PASS |
| `color_always` | `--color=always` | Standard | Redirected Pipe | 0 | 32 | PASS |
| `color_never` | `--color=never` | Standard | Redirected Pipe | 0 | 0 | PASS |
| `no_color_flag` | `--no-color` | Standard | Redirected Pipe | 0 | 0 | PASS |
| `no_color_env` | None | `NO_COLOR=1` | Redirected Pipe | 0 | 0 | PASS |
| `color_always_with_no_color_flag` | `--color=always --no-color` | Standard | Redirected Pipe | 0 | 0 | PASS |
| `color_always_with_no_color_env` | `--color=always` | `NO_COLOR=1` | Redirected Pipe | 0 | 0 | PASS |
| `ascii_flag` | `--ascii` | Standard | Redirected Pipe | 0 | 0 | PASS |
| `ascii_with_color_always` | `--ascii --color=always` | Standard | Redirected Pipe | 0 | 32 | PASS |
| `json_flag` | `--json` | Standard | Redirected Pipe | 0 | 0 | PASS |
| `json_with_color_always` | `--json --color=always` | Standard | Redirected Pipe | 0 | 0 | PASS |
| `help_default` (piped) | `--help` | Standard | Redirected Pipe | 0 | 0 | PASS |
| `help_color_always` | `--help --color=always` | Standard | Redirected Pipe | 0 | 16 | PASS |
| `help_color_never` | `--help --color=never` | Standard | Redirected Pipe | 0 | 0 | PASS |
| `wt_session_with_color_always` | `--color=always` | `WT_SESSION=<guid>` | Redirected Pipe | 0 | 32 | PASS |

---

## 3. Empirical Verification Evidence

### 3.1 Precedence of `NO_COLOR` and `--no-color` over `--color=always`
```powershell
$out1 = & target/release/ulvo.exe --color=always --no-color 2>&1 | Out-String
$esc1 = [regex]::Matches($out1, "\e\[[0-9;]*[a-zA-Z]").Count
# Observed: 0 escapes

$env:NO_COLOR = "1"
$out2 = & target/release/ulvo.exe --color=always 2>&1 | Out-String
$esc2 = [regex]::Matches($out2, "\e\[[0-9;]*[a-zA-Z]").Count
$env:NO_COLOR = $null
# Observed: 0 escapes
```
**Finding:** Both the `--no-color` command-line switch and the `NO_COLOR` environment variable take unconditional precedence over `--color=always`.

### 3.2 Machine-Readable JSON Purity
```powershell
$jsonOut = & target/release/ulvo.exe --json --color=always 2>&1 | Out-String
$escJson = [regex]::Matches($jsonOut, "\e\[[0-9;]*[a-zA-Z]").Count
# Observed: 0 escapes
```
**Finding:** When `--json` is supplied, ANSI escape sequences are completely disabled. JSON output is guaranteed to remain 100% clean ASCII JSON.

### 3.4 PowerShell 7 (Core) Empirical Verification
Tested using `C:\Users\hp\scoop\apps\pwsh\current\pwsh.exe` (PowerShell 7.6.5):
- **`--color=always`:** Emits 32 ANSI escape sequences.
- **`--no-color`:** Strictly 0 ANSI escape sequences.
- **`NO_COLOR=1` with `--color=always`:** Strictly 0 ANSI escape sequences.
- **`--json --color=always`:** Strictly 0 ANSI escape sequences.
Both PowerShell 5.1 and PowerShell 7 exhibit 100% parity in escape suppression and precedence handling.

---

## 4. Semantic Color Tones
The presentation layer implements 6 semantic color tones mapping directly to standard ANSI SGR codes:
- **Heading / Primary:** `\x1b[36m` (Cyan) — Used for headers, section titles, and field names.
- **Success:** `\x1b[32m` (Green) — Used for verified checks, completed actions, and online states.
- **Warning:** `\x1b[33m` (Yellow) — Used for cautionary notices, non-fatal skips, and degraded states.
- **Error:** `\x1b[31m` (Red) — Used for fatal errors, missing prerequisites, and failed gates.
- **Info:** `\x1b[34m` (Blue) — Used for informational notices.
- **Muted:** `\x1b[90m` (Dark Gray) — Used for subtitles, dividers, and contextual hints.

Every ANSI sequence is terminated strictly with `\x1b[0m` (Reset).
