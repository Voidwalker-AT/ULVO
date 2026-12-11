# ULVO User Privacy Controls

- **CLI:** `ulvo legal license|terms|privacy`, `ulvo telemetry status [--json]`, `ulvo telemetry enable --level basic|extended`, `ulvo telemetry disable`, `ulvo telemetry preview [--json]`, `ulvo telemetry export --output <file>`, `ulvo telemetry clear`, `ulvo setup`.
- **Desktop GUI:** First-run setup flow (Welcome -> Terms & Licence -> Optional Diagnostics defaulting to Disabled) and permanent `Settings -> Privacy & Diagnostics` panel.
- **Agent / MCP:** Read-only telemetry status and bounded manual export preview; agents cannot silently enable telemetry or transmit without explicit bundle-bound user approval.
- **Non-Interactive Safety:** Non-interactive invocations never block on consent prompts and never pollute structured `--json` stdout.
