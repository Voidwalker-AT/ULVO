# CLI Integration Report: ULVO v1.2.0

**Audit Date:** 2026-11-08  
**Platform:** Windows 11 Enterprise x64  
**Git Branch:** `codex/cli-final-integration-coordinated-deployment`  
**Git HEAD:** `c18c7f5`  
**Installed Target:** `E:\Workspace\Active\ULVO\bin\ulvo.exe` (SHA-256: `ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b`)  
**Installed Agent:** `E:\Workspace\Active\ULVO\bin\ulvo-agent.exe` (SHA-256: `41154819ab79ded350bc9aae93bf761001262efaf623614a25ee29a87fe88f00`)  
**Verdict:** FULLY INTEGRATED & GLOBALLY DEPLOYED (VERIFIED PASS)

---

## 1. Executive Summary

Prior to this milestone, running `ulvo` globally invoked a legacy build from October 24, 2026 (SHA-256: `9542dc...34c4`). When run without subcommands, that binary exited with return code 1 and emitted a raw, unorganized Clap help screen. Multiple advanced presentation, cache management, ecosystem discovery, and agent security features implemented across previous development milestones (`codex/cli-first-modernization`, `codex/cli-terminal-presentation`, `codex/agent-lifecycle-security`, `codex/native-ecosystem-cache-routing-reliability`) were present in the source repository but had not been deployed to the global installation due to an earlier acceptance helper collision with PowerShell's built-in `cli` alias (`Clear-Item`).

This milestone successfully:
1. Canonicalized the CLI source architecture within `crates/ulvo-cli`.
2. Refined the default status dashboard (`daily.rs`) to adhere strictly to the target visual hierarchy.
3. Hardened terminal presentation, ASCII fallback, and column wrapping (`presentation.rs`).
4. Replaced the old October 24 binary with a release build (`cargo build --release --offline`) via a Windows-safe atomic replacement protocol.
5. Qualified the deployed CLI and agent pair through complete native acceptance (`test-installed-pair-acceptance.ps1`), 271 passing workspace Rust tests, and 358 passing tests in the protected `CrossModalLab` environment with active NVIDIA RTX 2050 CUDA acceleration.

---

## 2. Source Architecture Canonicalization

The canonical CLI implementation resides entirely in `crates/ulvo-cli`:

| Module | Canonical Responsibility | Key Invariants |
| :--- | :--- | :--- |
| `src/main.rs` | CLI entry point, argument parsing via Clap, execution dispatch, diagnostic logging | Non-inspection commands log to structured SQLite/JSON store; zero-scan daily default |
| `src/daily.rs` | Local status dashboard, current project discovery, zero-scan project listing | Resolves current project by searching ancestors for `.ulvo/manifest.toml` without filesystem scan |
| `src/help.rs` | Derives grouped 5-category help screens from Clap metadata | Single source of truth; no secondary command parser; handles global flags transparently |
| `src/presentation.rs` | Terminal abstraction, Win32 VT console initialization, semantic coloring, wrapping, ASCII fallback, pure ASCII JSON escaping | Detects stdout/stderr redirection, respects `NO_COLOR`, escapes non-ASCII characters (`\uXXXX`) |

### Eliminated Anti-Patterns:
- **No Secondary Parser**: Earlier prototypes experimented with hand-rolled help parsers. `help.rs` constructs Clap help templates dynamically from Clap's own subcommand registry, guaranteeing 100% flag and alias synchronization.
- **No Startup Crawls**: Running `ulvo` or `ulvo status` reads only `vault/registry/projects.json` via read-only memory loading. It never triggers recursive filesystem scans, network probes, or GPU driver queries.
- **Pure ASCII JSON Escaping**: Native Windows PowerShell 5.1 pipelines inherit OEM codepages (e.g. CP437). Emitting raw UTF-8 into redirected stdout causes character corruption (e.g. `\ufffd`). `presentation::ascii_json` guarantees that every non-ASCII code unit is formatted as `\uXXXX`, ensuring lossless decoding across all shells.

---

## 3. Subcommand Organization & Categorization

The command parser organizes all subcommands into 5 logical categories:

```text
PROJECTS & EXECUTION:
  ls [aliases: list]
               List recorded projects without scanning or updating the registry
  info         Inspect the nearest project, or an explicit project directory
  inspect      Inspect a project directory and its native manifests
  project      Project commands for inspecting, resolving, and diagnosing projects
  workspace    Review workspace discovery and storage reports
  run          Run a command inside an ephemeral or managed ULVO project environment
  exec         Execute a tool or command through the ULVO Unified Execution Gateway

ENVIRONMENTS & RUNTIMES:
  env          Environment lifecycle management commands
  inventory [aliases: tools]
               List detected tools; probe versions only with --verify
  vault        Inspect and manage registered vault resources
  toolchain    Universal multi-ecosystem toolchain inventory and staged adoption
  catalog      Universal catalog of managed and available language runtimes, compilers, and toolchains

STORAGE & CACHES:
  cache        Package-cache governance, audit, and storage budgets
  storage      Universal storage intelligence, vault accounting, and deduplication reporting

DIAGNOSTICS:
  status       Concise local status and getting-started guidance; no discovery scan
  logs         Bounded structured operation diagnostics
  gpu          GPU hardware, driver, and framework compatibility inspection
  doctor       System-wide diagnostic check verifying vault durability, gateway, runtimes, GPU and storage

SYSTEM & ADVANCED:
  setup        Offline first-run setup; no downloads or project migration are implied
  repair       Plan or explicitly apply reversible metadata repair
  migrate      Automated workspace-wide Python virtual-environment migration system
  agent        Background reconciliation agent management
  ps [aliases: processes]
               List environments with active ULVO-owned process/lease records
  help         Print this message or the help of the given subcommand(s)
```

---

## 4. Key Verification Findings

1. **Global Entrypoint Resolution**:
   - `where.exe ulvo` resolves directly to `E:\Workspace\Active\ULVO\bin\ulvo.exe`.
   - Running `ulvo` globally launches the newly deployed binary and exits with code 0.
2. **Default Status Dashboard**:
   - Running `ulvo` with no arguments produces the formatted 4-item workspace overview (`Vault`, `Project`, `Agent`, `Status`) and 5-item quick start guidance.
3. **PowerShell Alias Collision Remediated**:
   - The test harness was audited to confirm that no bare `cli` invocations occur.
   - `Assert-UlvoAcceptanceCommandResolution` validates that all helper functions bind to their explicit script blocks and detects the built-in `cli -> Clear-Item` alias without interference.
4. **Machine-Readable JSON Output**:
   - Running `ulvo --json` produces valid JSON schema version 1 with zero ANSI sequences.
