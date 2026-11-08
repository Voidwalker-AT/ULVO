# ULVO — Help Screen Layout Correction & Wrapping Report

**Date:** 2026-11-08  
**Component:** `crates/ulvo-cli/src/help.rs`, `presentation.rs`, `main.rs`  
**Test Harness:** `cargo test -p ulvo-cli`, `scripts/test_help_formatting.py`  
**Status:** VERIFIED & COMPLIANT  

---

## 1. Executive Summary

This report documents the resolution of layout irregularities, jagged alignment, and awkward line-wrapping defects in the ULVO CLI help subsystem (`ulvo --help` and subcommand help screens).

The corrected implementation provides:
1. **Uniform Left-Aligned Subcommands:** Every command description begins at exactly column 17, with visible aliases cleanly appended at the end of the description.
2. **Hanging Indentation for Long Descriptions:** Option and subcommand continuation lines are indented to match their column start position instead of wrapping to column 0.
3. **Complete Option Documentation:** Added doc comments for `--json`, `--vault-root`, and `--config-root`, eliminating previously blank description fields.
4. **Narrow Terminal Protection:** Tested down to 28 columns with zero line overflows.

---

## 2. Before vs. After Alignment Comparison

### 2.1 Subcommand Alignment

#### Before (Jagged Multi-Line Misalignment)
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
...
SYSTEM & ADVANCED:
  ...
  ps [aliases: processes]
               List environments with active ULVO-owned process/lease records
```

#### After (Uniform Column-17 Alignment)
```text
PROJECTS & EXECUTION:
  ls             List recorded projects without scanning or updating the
                 registry [aliases: list]
  info           Inspect the nearest project, or an explicit project directory
  inspect        Inspect a project directory and its native manifests
  project        Project commands for inspecting, resolving, and diagnosing
                 projects
  workspace      Review workspace discovery and storage reports
  run            Run a command inside an ephemeral or managed ULVO project
                 environment
  exec           Execute a tool or command through the ULVO Unified Execution
                 Gateway

ENVIRONMENTS & RUNTIMES:
  env            Environment lifecycle management commands
  inventory      List detected tools; probe versions only with --verify
                 [aliases: tools]
  vault          Inspect and manage registered vault resources
  toolchain      Universal multi-ecosystem toolchain inventory and staged
                 adoption
  catalog        Universal catalog of managed and available language runtimes,
                 compilers, and toolchains

SYSTEM & ADVANCED:
  setup          Offline first-run setup; no downloads or project migration are
                 implied
  repair         Plan or explicitly apply reversible metadata repair
  migrate        Automated workspace-wide Python virtual-environment migration
                 system
  agent          Background reconciliation agent management
  ps             List environments with active ULVO-owned process/lease records
                 [aliases: processes]
  help           Print this message or the help of the given subcommand(s)
```

---

### 2.2 Global Options Formatting

#### Before (Blank Entries & Column 0 Wrap)
```text
Options:
      --color <COLOR>  Color policy; NO_COLOR and --no-color take precedence [default: auto] [possible values: auto, always, never]
      --no-color       Disable color on both output streams, including help
      --ascii          Use ASCII status symbols; filenames and values remain unchanged
      --json           
      --vault-root <VAULT_ROOT>  
      --config-root <CONFIG_ROOT>  
  -h, --help           Print help
  -V, --version        Print version
```
*(When `--color` wrapped on narrow screens, continuation lines wrapped directly to column 0:)*
```text
      --color <COLOR>              Color policy (auto, always, never); NO_COLOR
takes precedence [default: auto] [possible values: auto, always, never]
```

#### After (Fully Documented with Hanging Indent at Column 35)
```text
Options:
      --color <COLOR>              Color policy (auto, always, never); NO_COLOR
                                   takes precedence [default: auto] [possible
                                   values: auto, always, never]
      --no-color                   Disable color on both output streams,
                                   including help
      --ascii                      Use ASCII status symbols; filenames and
                                   values remain unchanged
      --json                       Emit machine-readable ASCII JSON without
                                   ANSI escape sequences
      --vault-root <VAULT_ROOT>    Explicit workstation vault root override
      --config-root <CONFIG_ROOT>  Explicit configuration and diagnostic store
                                   root override
  -h, --help                       Print help
  -V, --version                    Print version
```

---

## 3. Implementation Details

### 3.1 Two-Column Gap Detection Algorithm
In `crates/ulvo-cli/src/presentation.rs`, `find_two_column_gap` parses lines emitted by Clap:
```rust
fn find_two_column_gap(line: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    let n = bytes.len();
    let mut i = 0;
    while i < n && bytes[i].is_ascii_whitespace() { i += 1; }
    if i >= n { return None; }
    while i < n && !bytes[i].is_ascii_whitespace() { i += 1; }
    while i < n {
        if bytes[i] == b' ' {
            let start = i;
            while i < n && bytes[i] == b' ' { i += 1; }
            if (i - start) >= 2 && i < n && !bytes[i].is_ascii_whitespace() {
                return Some(i);
            }
        } else {
            i += 1;
        }
    }
    None
}
```
This isolates the start column (`desc_col`) of the description while ignoring:
- Single spaces inside option arguments (e.g., `--color <COLOR>`).
- Heading lines ending with `:`.
- Example lines (`ulvo run -- python script.py`).

### 3.2 Width Testing Verification
The wrapping routine was evaluated across 5 terminal widths:
- **120 columns:** Standard wide terminal. All single-line descriptions remain single-line.
- **100 columns:** Standard desktop terminal. Clean alignment throughout.
- **80 columns:** Standard POSIX minimum. All subcommands and options wrap with hanging indent. Maximum line length observed: `<= 80`.
- **60 columns:** Compact pane. Descriptions wrap cleanly with 17-space indent.
- **28 columns:** Extreme narrow split. Single-column fallback activates with 2-space indent. Zero lines exceed 28 columns.
