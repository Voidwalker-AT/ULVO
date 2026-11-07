# Terminal Presentation Specification: ULVO v1.2.0

**Audit Date:** 2026-11-07  
**Subsystem:** Terminal UX, Color Science & Stream Decoupling  
**Status:** QUALIFIED & VERIFIED  

---

## 1. Visual Design Principles

The modernized ULVO CLI presentation follows strict terminal engineering standards:
1. **Restrained Functional Palette**: ANSI colors are applied semantically to convey status, hierarchy, and urgency—never decorative noise.
2. **Terminal Capability Autodetection**: Automatically discovers VT console support, TTY redirection, narrow windows, and OEM codepage limitations.
3. **Stream Purity**: Standard output (`stdout`) delivers requested human or machine data; diagnostic notices and errors route strictly to standard error (`stderr`).
4. **Encoding Immunity**: Machine output (`--json`) strictly emits pure ASCII with KaTeX/Unicode escaping (`\uXXXX`) to guarantee zero corruption on legacy Windows PowerShell 5.1 hosts.

---

## 2. Color Palette & Tone Mapping

ULVO defines a 7-tone semantic color system implemented in `crates/ulvo-cli/src/presentation.rs`:

| Tone | ANSI SGR Code | Visual Purpose | Example Usage |
| :--- | :--- | :--- | :--- |
| `Heading` | `1;36` (Bold Cyan) | Section headers, product branding | `ULVO  v1.2.0`, `QUICK START:` |
| `Success` | `32` (Green) | Successful operations, affirmative status | `OK`, `YES` (disposable) |
| `Warning` | `33` (Yellow) | Action required, pending plans, dry runs | `! Plan expires in 15m` |
| `Error` | `31` (Red) | Fatal errors, validation failures | `x Invalid plan signature` |
| `Info` | `34` (Blue) | Secondary status, informative notices | Informative fields, neutral highlights |
| `Muted` | `90` (Bright Black / Gray) | Metadata labels, decorative dividers | `Vault`, `Agent`, `───` |
| `Default` | `0` (Reset) | Body text, table rows, file paths | `E:\Workspace\Active\ULVO` |

---

## 3. Precedence & Fallback Hierarchy

Terminal presentation flags follow strict precedence rules:

```mermaid
flowchart TD
    A[CLI Invocation] --> B{Explicit --json?}
    B -- Yes --> C[Emit ASCII JSON to stdout, zero ANSI]
    B -- No --> D{Explicit --no-color or NO_COLOR env?}
    D -- Yes --> E[Plain text, zero ANSI codes]
    D -- No --> F{Explicit --color=always?}
    F -- Yes --> G[Enable Windows VT mode & force ANSI]
    F -- No --> H{Explicit --color=never?}
    H -- Yes --> E
    H -- No --> I{Is stdout a Terminal/TTY?}
    I -- Yes --> J[Full ANSI VT Color Palette]
    I -- No --> E
```

### Windows Console VT Mode (`SetConsoleMode`):
When `--color=always` is specified in legacy Windows conhost environments, ULVO executes:
```rust
#[cfg(windows)]
unsafe {
    let handle = GetStdHandle(-11i32 as u32);
    let mut mode = 0u32;
    if GetConsoleMode(handle, &mut mode) != 0 {
        SetConsoleMode(handle, mode | 0x0004); // ENABLE_VIRTUAL_TERMINAL_PROCESSING
    }
}
```
This guarantees that ANSI escape sequences are rendered correctly rather than displayed as raw characters.

---

## 4. Typography, Dividers & Fallbacks

- **Horizontal Dividers**: Rendered as smooth Unicode box-drawing characters (`─`, code `\u2500`). When `--ascii` is enabled, automatically falls back to standard ASCII hyphens (`-`).
- **Path Sanitization**: All Win32 extended UNC prefixes (`\\?\`) are stripped using `ulvo_core::strip_unc_prefix()` before terminal rendering.
- **Table Formatting**: Column widths are dynamically calculated based on terminal width and content length, preventing line wrapping and horizontal distortion.
