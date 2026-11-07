# PowerShell Compatibility Report: ULVO v1.2.0

**Audit Date:** 2026-11-07  
**Environments Tested:** Windows PowerShell 5.1 (`powershell.exe`) & PowerShell 7.4+ (`pwsh.exe`)  
**Status:** FULL COMPLIANCE CONFIRMED  

---

## 1. Executive Summary

Windows command-line utilities frequently suffer subtle regressions when used across PowerShell 5.1 and PowerShell 7 due to differences in default character encodings, pipeline object conversion, ANSI escape sequence handling, and console host VT modes.

ULVO v1.2.0 incorporates targeted defenses to guarantee seamless compatibility across both shells without requiring configuration changes or environment variable modifications from the user.

---

## 2. Encoding Defense & JSON ASCII Escaping

### The Problem:
- Windows PowerShell 5.1 inherits the Windows console OEM code page (typically CP437 or CP850). When standard output from a native binary is piped into `ConvertFrom-Json` or redirected to a file, multibyte UTF-8 characters (such as `─`, `✔`, `✖`, `Ω`) are often decoded as garbled sequences (`â`, etc.).
- PowerShell 7 defaults to UTF-8 everywhere, causing scripts written for PowerShell 7 to break unexpectedly when executed on standard PowerShell 5.1.

### The ULVO Defense:
ULVO enforces the `ascii_json()` filter across all `--json` serialization routines:
```rust
fn ascii_json(text: &str) -> Cow<'_, str> {
    if text.is_ascii() { return text.into(); }
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            write!(out, "\\u{:04x}", c as u32).unwrap();
        }
    }
    out.into()
}
```
Because the JSON output consists exclusively of 7-bit ASCII characters, it is physically impossible for PowerShell 5.1 to misinterpret code pages during pipeline streaming.

---

## 3. Terminal & VT Color Handling

### Standard Conhost Support:
- In Windows PowerShell 5.1 running under `conhost.exe`, ANSI VT processing is disabled by default unless explicitly initialized by the application.
- When `--color=always` is passed, ULVO invokes `SetConsoleMode` with `ENABLE_VIRTUAL_TERMINAL_PROCESSING` (`0x0004`) on the active console buffer.
- This ensures that forced color renders vibrant 24-bit colors in PowerShell 5.1 without emitting raw escape characters.

### Pipeline Auto-Detection:
When stdout is redirected (`ulvo ls | Out-File list.txt` or `ulvo status | grep ...`), ULVO automatically detects that `stdout.is_terminal()` is false and disables all ANSI styling, ensuring pure plain text is captured.

---

## 4. Test Verification Matrix

| Test Scenario | PowerShell 5.1 | PowerShell 7.4 | Verdict |
| :--- | :--- | :--- | :--- |
| `ulvo` default startup screen | Clean rendering, box-drawing intact | Clean rendering, box-drawing intact | **PASS** |
| `ulvo --help` | Correct column alignment | Correct column alignment | **PASS** |
| `ulvo ls --json \| ConvertFrom-Json` | 100% parse success, zero ANSI codes | 100% parse success, zero ANSI codes | **PASS** |
| `ulvo cache --json \| ConvertFrom-Json`| 100% parse success, numeric types intact | 100% parse success, numeric types intact | **PASS** |
| `ulvo --no-color` | Zero ANSI escape codes in output | Zero ANSI escape codes in output | **PASS** |
| `ulvo --ascii` | ASCII hyphens replacing Unicode dividers | ASCII hyphens replacing Unicode dividers | **PASS** |
| `ulvo run -- python ...` | Child streams passthrough without interception | Child streams passthrough without interception | **PASS** |
| Native Exit Codes | `$LASTEXITCODE` correctly propagated | `$LASTEXITCODE` correctly propagated | **PASS** |
