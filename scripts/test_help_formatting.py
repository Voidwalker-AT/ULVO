import re

def wrap_words(text, width):
    words = text.split()
    if not words:
        return [""]
    lines = []
    cur = []
    cur_len = 0
    for w in words:
        if cur and (cur_len + 1 + len(w) > width):
            lines.append(" ".join(cur))
            cur = [w]
            cur_len = len(w)
        else:
            if cur:
                cur.append(w)
                cur_len += 1 + len(w)
            else:
                cur = [w]
                cur_len = len(w)
    if cur:
        lines.append(" ".join(cur))
    return lines

def wrap_help_line(raw_line, width):
    if not raw_line.strip():
        return [raw_line]
    if raw_line.endswith(":") or raw_line.startswith("Usage:"):
        return wrap_words(raw_line, width)
    
    leading_spaces = len(raw_line) - len(raw_line.lstrip())
    trimmed = raw_line.lstrip()

    # Detect gap of 2 or more spaces:
    gap_match = re.search(r"\S(  +)\S", raw_line)
    if gap_match:
        desc_col = gap_match.start(1) + len(gap_match.group(1))
        avail = width - desc_col
        if width >= 40 and avail >= 15:
            col1 = raw_line[:desc_col]
            col2 = raw_line[desc_col:].strip()
            wrapped_desc = wrap_words(col2, avail)
            if not wrapped_desc:
                return [col1.rstrip()]
            res = [col1 + wrapped_desc[0]]
            indent = " " * desc_col
            for cont in wrapped_desc[1:]:
                res.append(indent + cont)
            return res

    # Single column fallback / narrow terminal:
    indent_len = min(leading_spaces, max(1, width - 10))
    indent = " " * indent_len
    avail = max(1, width - indent_len)
    wrapped = wrap_words(trimmed, avail)
    res = []
    for idx, l in enumerate(wrapped):
        if idx == 0:
            res.append(" " * leading_spaces + l)
        else:
            res.append(indent + l)
    return res

# Test sample help text
sample = """ULVO — Universal Language & Virtual Environment Orchestrator

Usage: ulvo [OPTIONS] [COMMAND]

PROJECTS & EXECUTION:
  ls            List recorded projects without scanning or updating the registry [aliases: list]
  info          Inspect the nearest project, or an explicit project directory
  inspect       Inspect a project directory and its native manifests
  project       Project commands for inspecting, resolving, and diagnosing projects
  workspace     Review workspace discovery and storage reports
  run           Run a command inside an ephemeral or managed ULVO project environment
  exec          Execute a tool or command through the ULVO Unified Execution Gateway

ENVIRONMENTS & RUNTIMES:
  env           Environment lifecycle management commands
  inventory     List detected tools; probe versions only with --verify [aliases: tools]
  vault         Inspect and manage registered vault resources
  toolchain     Universal multi-ecosystem toolchain inventory and staged adoption
  catalog       Universal catalog of managed and available language runtimes, compilers, and toolchains

STORAGE & CACHES:
  cache         Package-cache governance, audit, and storage budgets
  storage       Universal storage intelligence, vault accounting, and deduplication reporting

DIAGNOSTICS:
  status        Concise local status and getting-started guidance; no discovery scan
  logs          Bounded structured operation diagnostics
  gpu           GPU hardware, driver, and framework compatibility inspection
  doctor        System-wide diagnostic check verifying vault durability, gateway, runtimes, GPU and storage

SYSTEM & ADVANCED:
  setup         Offline first-run setup; no downloads or project migration are implied
  repair        Plan or explicitly apply reversible metadata repair
  migrate       Automated workspace-wide Python virtual-environment migration system
  agent         Background reconciliation agent management
  ps            List environments with active ULVO-owned process/lease records [aliases: processes]
  help          Print this message or the help of the given subcommand(s)

Options:
      --color <COLOR>              Color policy (auto, always, never); NO_COLOR takes precedence [default: auto] [possible values: auto, always, never]
      --no-color                   Disable color on both output streams, including help
      --ascii                      Use ASCII status symbols; filenames and values remain unchanged
      --json                       Emit machine-readable ASCII JSON without ANSI escape sequences
      --vault-root <VAULT_ROOT>    Explicit workstation vault root override
      --config-root <CONFIG_ROOT>  Explicit configuration and diagnostic store root override
  -h, --help                       Print help
  -V, --version                    Print version

Examples:
  ulvo ls
  ulvo info
  ulvo env
  ulvo run -- python script.py
  ulvo doctor
"""

for w in [60, 80, 100, 120, 28]:
    print(f"===================== WIDTH {w} =====================")
    out_lines = []
    for line in sample.splitlines():
        out_lines.extend(wrap_help_line(line, w))
    rendered = "\n".join(out_lines)
    max_len = max(len(l) for l in out_lines) if out_lines else 0
    print(f"Max line length: {max_len} (limit: {w})")
    assert max_len <= w, f"Line exceeded width: {max_len} > {w}"
    for l in out_lines[:35]:
        print(l)
    print("...\n")

print("ALL WIDTH TESTS PASSED (60, 80, 100, 120, 28)")
