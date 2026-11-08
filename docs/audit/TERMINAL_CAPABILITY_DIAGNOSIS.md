# ULVO — Terminal Capability Diagnosis & Defect Attribution Report

**Date:** 2026-11-08  
**Component:** `crates/ulvo-cli` (Terminal Presentation & Help Subsystem)  
**Target Environment:** Windows 11 / PowerShell 5.1 ConsoleHost & Windows Terminal  
**Status:** COMPLETE & EMPIRICALLY GROUNDED  

---

## 1. Executive Summary

This diagnostic audit isolates and explains the three reported terminal presentation defects in the globally accessible ULVO CLI (`bin/ulvo.exe`):
1. **ANSI Color Defaulting to Plain Text:** Running `ulvo` defaulted to plain text without ANSI escape sequences in standard PowerShell 5.1 ConsoleHost sessions.
2. **Persistent Fallback to ASCII Symbols:** `ulvo` emitted ASCII status indicators (`*`, `>`, `-`) instead of modern Unicode symbols (`◆`, `●`, `›`, `─`), even when running inside Windows Terminal (`WT_SESSION` active).
3. **Help Layout Jagged Indentation & Awkward Wrapping:** Subcommands with aliases broke onto secondary lines, options lacked descriptions (`--json`, `--vault-root`, `--config-root`), and continuation lines wrapped to column 0 without hanging indent.

Every defect was traced to concrete logic in `crates/ulvo-cli/src/presentation.rs`, `crates/ulvo-cli/src/help.rs`, and `crates/ulvo-cli/src/main.rs`. Zero architectural rewrites were required.

---

## 2. Root Cause Analysis

### 2.1 Defect 1: Virtual Terminal Processing Not Initialized in Auto Mode

#### Observed Symptom
Running `ulvo` in a standard PowerShell 5.1 window produced monochrome output identical to `ulvo --color=never`.

#### Diagnostic Investigation
Under Win32 ConsoleHost, standard output handles (`STD_OUTPUT_HANDLE`, `-11`) do **not** have `ENABLE_VIRTUAL_TERMINAL_PROCESSING` (`0x0004`) enabled by default. External applications must explicitly invoke `SetConsoleMode(handle, mode | 0x0004)` to enable ANSI escape parsing.

Inspection of `crates/ulvo-cli/src/presentation.rs` (pre-fix):
```rust
// crates/ulvo-cli/src/presentation.rs (Prior defect)
pub fn detect(color: Color, no_color: bool, ascii: bool, json: bool) -> Self {
    let out = io::stdout().is_terminal();
    let err = io::stderr().is_terminal();
    let disabled = json || no_color || std::env::var_os("NO_COLOR").is_some_and(|s| !s.is_empty());
    #[cfg(windows)]
    if color == Color::Always && !disabled {
        terminal::enable_vt();
    }
    Self {
        stdout_color: Self::policy(color, disabled, out, terminal::ansi(false)),
        stderr_color: Self::policy(color, disabled, err, terminal::ansi(true)),
        ...
    }
}
```

Notice that `terminal::enable_vt()` was **only** invoked when `color == Color::Always`.
Under the default `Color::Auto`:
1. `enable_vt()` was never called.
2. `terminal::ansi(false)` inspected `GetConsoleMode(..., &mode) != 0 && (mode & 4 != 0)`.
3. Because VT was never enabled on the console handle, `mode & 4` was `0`, returning `false`.
4. `Theme::policy(Color::Auto, false, true, false)` evaluated `terminal && ansi` -> `true && false` -> `false`!
5. Consequently, `stdout_color` resolved to `false`, stripping all ANSI escape codes.

#### Remediation
In `presentation.rs`, `terminal::enable_vt()` is now invoked for all non-disabled runs where `color != Color::Never`. When stdout is an interactive console handle, VT processing is enabled immediately, allowing `terminal::ansi(false)` to report `true` and color to render natively.

---

### 2.2 Defect 2: Flawed UTF-8 Capability Detection & Code Page Coupling

#### Observed Symptom
Running `ulvo` emitted `* ULVO` and `-----------------------` instead of `◆ ULVO` and `───────────────────────`, even inside Windows Terminal.

#### Diagnostic Investigation
In `crates/ulvo-cli/src/presentation.rs`:
```rust
// crates/ulvo-cli/src/presentation.rs (Prior defect)
pub fn utf8() -> bool { unsafe { GetConsoleOutputCP() == 65001 } }
...
unicode: !ascii && (out || err) && terminal::utf8(),
```

Two separate issues caused Unicode suppression:
1. **Coupling to Global Code Page (`GetConsoleOutputCP()`):** Standard English Windows installations use OEM code page 437 by default. Even when running inside Windows Terminal (`WT_SESSION` set) or VS Code (`TERM_PROGRAM=vscode`), `GetConsoleOutputCP()` returns `437` unless the user has explicitly changed their system configuration via `chcp 65001`. Windows Terminal uses DirectWrite font fallback and natively handles UTF-8 output regardless of the console code page. By strictly requiring code page 65001, `terminal::utf8()` returned `false` for virtually all Windows users.
2. **Piping Suppression:** The predicate `(out || err)` checked whether stdout or stderr was a console handle (`io::stdout().is_terminal()`). Whenever a user piped output (e.g., in a diagnostic test like `ulvo 2>&1 | Out-String` or redirecting to a file), `(out || err)` became `false`, forcing ASCII fallback even when `--color=always` was specified.
3. **PowerShell 5.1 Pipeline Decoding Nuance:** In Windows PowerShell 5.1, `[Console]::OutputEncoding` defaults to IBM437. When an external CLI writes UTF-8 bytes for `◆` (`0xE2 0x97 0x86`) to a PowerShell pipeline (`| Out-String`), PowerShell decodes those bytes through IBM437 into characters `[915, 249, 229]`. When rendered directly to a console window or in UTF-8 (`[Console]::OutputEncoding = UTF8`), the glyph displays as `◆`.

#### Remediation
In `presentation.rs`:
1. `terminal::utf8()` now recognizes modern terminal environments:
   - `GetConsoleOutputCP() == 65001`
   - `std::env::var_os("WT_SESSION").is_some()` (Windows Terminal)
   - `TERM_PROGRAM` is `vscode` or `cursor`
   - Modern `TERM` emulators (`xterm`, `alacritty`, `kitty`, `wezterm`)
2. `unicode` computation is decoupled from handle redirection:
   `unicode: !ascii && terminal::utf8()`
3. `--ascii` strictly disables Unicode across all environments.

---

### 2.3 Defect 3: Help Screen Formatting & Option Wrapping

#### Observed Symptom
1. Subcommands with aliases wrapped awkwardly across lines.
2. Global options `--json`, `--vault-root`, and `--config-root` had blank descriptions in `--help`.
3. Long option descriptions wrapped to column 0 without hanging indent.

#### Diagnostic Investigation
1. In `crates/ulvo-cli/src/help.rs`:
   ```rust
   let name_col = format!("{name}{alias}");
   if name_col.len() <= 12 {
       groups[group(name)].push(format!("  {:<12} {}\n", name_col, about));
   } else {
       groups[group(name)].push(format!("  {name_col}\n               {}\n", about));
   }
   ```
   Commands with aliases (`ls [aliases: list]` len 18, `inventory [aliases: tools]` len 27, `ps [aliases: processes]` len 23) exceeded 12 characters, pushing their descriptions to line 2 indented 15 spaces. All other commands formatted inline at column 15, causing severe vertical zigzagging.
2. In `crates/ulvo-cli/src/main.rs`:
   Fields `json`, `vault_root`, and `config_root` had no doc comments (`/// ...`). Clap extracts option help directly from doc comments, so without them, Clap emitted completely blank description columns.
3. In `crates/ulvo-cli/src/presentation.rs`:
   `clap_message` called naive `wrap(line, t.width)`. When a 107-character option description exceeded terminal width, line 2 wrapped to column 0, breaking the visual column hierarchy.

#### Remediation
1. In `help.rs`, format subcommands uniformly:
   `let desc = format!("{about}{alias}");`
   `groups[group(name)].push(format!("  {:<14} {}\n", name, desc));`
   All command names left-align at column 2 (2 spaces), and all descriptions consistently start at column 17.
2. In `main.rs`, added clear, concise doc comments for all global options.
3. In `presentation.rs`, implemented `wrap_help_line` with two-column gap detection (`\S(  +)\S`), hanging indentation aligned with `desc_col`, and narrow-terminal safety down to 28 columns.
