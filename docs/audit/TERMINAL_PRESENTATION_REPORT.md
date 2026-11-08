# Terminal Presentation Report: ULVO v1.2.0

**Audit Date:** 2026-11-08  
**Platform:** Windows 11 Enterprise x64  
**Harness:** `scripts/test-cli-presentation.py` & `scripts/test-installed-pair-acceptance.ps1`  
**Shells Tested:** PowerShell 7.6.5, Windows PowerShell 5.1, Windows Terminal, Redirected stdout/stderr  
**Verdict:** FULL COMPLIANCE ACROSS ALL PRESENTATION CONTRACTS (PASS)

---

## 1. Visual Hierarchy & Design System

The ULVO CLI uses a restrained, intentional design system that prioritizes clarity, readability, and structural alignment over decorative noise.

### Default Welcome Screen:
When invoked with no arguments in a terminal with color and Unicode support:

```text
  ◆ ULVO                                      v1.2.0
  Universal Language & Virtual Environment Orchestrator
  ───────────────────────────────────────────────────────

  WORKSPACE
  ● Vault       E:\Workspace\Active\ULVO\vault
  ● Project     E:\Workspace\Active\ULVO
  ● Agent       Not queried
  ● Status      No health check performed

  QUICK START
  › ulvo ls                 Browse projects
  › ulvo info               Inspect current project
  › ulvo env                Environment status
  › ulvo cache              Manage caches
  › ulvo doctor             Run diagnostics

  ───────────────────────────────────────────────────────
  Run ulvo --help for all commands.
```

### Alignment & Spacing Invariants:
1. **Left Indentation**: Content is indented by 2 spaces from the left terminal boundary (`  `).
2. **Header Alignment**: The header `◆ ULVO` and the version tag `v1.2.0` are aligned at column 57 (55 characters wide + 2 space indent).
3. **Horizontal Dividers**: Dividers (`─` in Unicode, `-` in ASCII) span exactly 55 characters with a 2-space left indent.
4. **WORKSPACE Section**:
   - Left column: `format!("  {:<14}{val}", label)` aligns all property values at column 16.
   - Bullets: `●` in Unicode, `*` in ASCII.
5. **QUICK START Section**:
   - Command column: `format!("  {:<26}{desc}", cmd)` aligns all command descriptions at column 28.
   - Pointers: `›` in Unicode, `>` in ASCII.
6. **Closing Footer**: Terminated with an identical 55-character divider and guidance line (`Run ulvo --help for all commands.`).

---

## 2. Semantic Color Palette

Colors are strictly functional and derived from terminal capability detection:

| Tone | ANSI Sequence | Palette Color | Semantic Usage |
| :--- | :--- | :--- | :--- |
| `Heading` | `\x1b[36m` | Cyan | Section headers (`WORKSPACE`, `QUICK START`), command names, status labels |
| `Muted` | `\x1b[90m` | Bright Black (Gray) | Dividers, subtitles, footer help instructions, offline status |
| `Success` | `\x1b[32m` | Green | Passing gates, operational agents, healthy resources (`✓` / `OK`) |
| `Warning` | `\x1b[33m` | Yellow | Stale plans, disposable caches, non-critical warnings (`!`) |
| `Error` | `\x1b[31m` | Red | Errors, missing manifests, verification failures (`✗` / `X`) |
| `Info` | `\x1b[34m` | Blue | Informational remarks and secondary hints |

---

## 3. Terminal & Shell Adaptation Matrix

ULVO inspects standard file handles and Windows console APIs before emitting formatting:

| Target Environment | Detection Mechanism | Symbols | Color | Line Wrapping |
| :--- | :--- | :--- | :--- | :--- |
| **PowerShell 7 (Interactive)** | `io::stdout().is_terminal() && terminal::ansi(false)` | Unicode (`◆`, `●`, `›`, `─`) | 24-bit / 16-color ANSI | Dynamic to console buffer |
| **Windows PowerShell 5.1** | `GetConsoleMode(h, &mode) && mode & 4` | ASCII (`*`, `>`, `-`) or Unicode if CP 65001 | VT enabled via Win32 API | Clamped to buffer width |
| **Narrow Terminal (COLUMNS=28)** | `terminal::width() < 40` | ASCII / Unicode | Preserved | Stacked field layout; every line <= 28 chars |
| **Redirected stdout (`ulvo > out.txt`)** | `!io::stdout().is_terminal()` | ASCII fallback | Stripped (zero ANSI) | Hard wrapped at 80 cols |
| **`NO_COLOR=1` Environment** | `env::var_os("NO_COLOR").is_some()` | ASCII / Unicode | Stripped (zero ANSI) | Preserved |
| **`--ascii` Flag** | Command-line option | ASCII (`*`, `>`, `-`) | Preserved if color enabled | Preserved |
| **`--json` Flag** | Command-line option | Raw ASCII JSON | Stripped (zero ANSI) | Pure JSON formatting |

---

## 4. Verification Evidence (Synthetic & Live)

### Synthetic Presentation Contract Suite (`test-cli-presentation.py`):
Executed against deployed release binary `E:\Workspace\Active\ULVO\bin\ulvo.exe`:

```json
{
  "passed": true,
  "checks": {
    "welcome-is-local-and-redirected-plain": true,
    "explicit-color": true,
    "no-color-flags-and-environment": true,
    "help-policy-at-root-and-subcommand": true,
    "json-purity-and-baseline-values": true,
    "error-streams-and-exit-codes": true,
    "narrow-unicode-paths-and-ascii-symbols": true,
    "aliases": true,
    "inspection-preserves-fixture-metadata": true
  },
  "binary_sha256": "ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b"
}
```

### Narrow Terminal Verification:
When `COLUMNS=28` is configured, `test-cli-presentation.py` verifies that across all commands (`ulvo`, `ulvo ls`, `ulvo info`, `ulvo env`, `ulvo tools`, `ulvo agent status`, `ulvo storage report`, `ulvo --help`), **100% of emitted lines are strictly <= 28 characters** and zero Unicode replacement characters (`\ufffd`) appear.
