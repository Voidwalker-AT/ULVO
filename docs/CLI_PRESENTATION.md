# Terminal presentation

Run `ulvo` for a small local welcome view and `ulvo --help` for grouped commands.
The welcome view reuses the recorded-project registry and current-project resolver.
It does not scan workspaces, resolve packages, query GPU hardware, contact the
agent or start a service. Its agent status says **Unknown (not queried)**.

Human output uses cyan headings/labels, green successful checks, yellow warnings,
red errors/blocked checks and gray secondary information. Values use the terminal
foreground. Wide tables and Unicode records become labelled rows; long values
wrap without truncating filenames or splitting extended graphemes. Wrapping uses
conservative UTF-8 budgets rather than assuming a particular font's cell widths.

## Controls

| Control | Behavior |
|---|---|
| `--color=auto` (default) | Color each interactive stream only when existing terminal capabilities allow ANSI |
| `--color=always` | Explicitly emit ANSI, including into redirected human output |
| `--color=never`, `--no-color` | Plain output on both streams, including help and errors |
| Nonempty `NO_COLOR` | Disable color, taking precedence over `--color=always` |
| `--ascii` | ASCII status symbols; original filenames and values remain Unicode |
| `COLUMNS` | Optional width override; otherwise use existing console width, falling back to 80 |

Windows capability queries only read console state. ULVO does not enable virtual
terminal modes, change code pages, edit profiles, modify PATH or alter terminal
configuration. A console whose ANSI mode is disabled gets plain automatic output;
use an ANSI-capable host and explicit color only when appropriate. Symbols use
ASCII when stdout is redirected or the console is not using UTF-8.

## Automation and encoding

Use `--json` for scripts. JSON values, numeric precision and structures are
preserved; non-ASCII characters use standard JSON `\u` escapes (including surrogate
pairs). This makes Unicode values survive native PowerShell pipelines even when
the host decodes native output with an inherited OEM code page. JSON serialization
never adds terminal colors. Human errors and operation-error messages use the
existing credential redactor. Operation failures retain exit1; parser failures
retain exit2; executed commands retain their own exit code. Help/version remain
text control responses, as before.

Human redirected bytes are UTF-8 and plain by default. A shell may decode or
transcode those bytes according to its own encoding; `--json | ConvertFrom-Json`
avoids that ambiguity for automation. ULVO does not change the shell's encoding.
Structured commands that already emitted JSON without `--json` (setup, repair,
logs list/show and batch migration review/apply) retain that behavior.

Presentation options are global; arguments following `ulvo run --` and `ulvo exec
--` belong to the child. Child stdout/stderr are not reformatted or recolored.
Do not assume arbitrary child output is JSON when passing ULVO's `--json` flag.

## Verification

`python scripts/test-cli-presentation.py --help` describes isolated executable
contract checks and an optional comparison binary. It registers only its own
synthetic fixture and performs no runtime installation or reclamation. The
existing CLI acceptance harness separately covers real managed-project execution.

This work changes presentation only. Exact environment storage audits remain
expensive, and the intermittent CIM inspection timeout has no established cause.
These concerns, installer qualification, clean-machine compatibility and release
publication are separate from terminal presentation acceptance.
