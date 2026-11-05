# Daily CLI workflow (development branch)

These conveniences are in source on the CLI modernization branch. They are not
present in the immutable published v1.2.0-beta.1 binary. Stable qualification and
native redistribution acceptance remain pending.

```powershell
cd <your-existing-managed-project>
ulvo                         # short local summary; no discovery or agent startup
ulvo info                    # nearest project inspection; no runtime required
ulvo env                     # current environment status; never provisions it
ulvo run -- python script.py # existing execution/lifecycle gateway
ulvo ls                      # recorded projects; no implicit scan or sync
ulvo tools                   # metadata-only alias for inventory
ulvo logs                    # existing bounded local diagnostic list
ulvo ps                      # environments with active ULVO process records
ulvo env ls                  # explicit full environment audit (can be expensive)
```

`info [path]`, `run <path> -- <command>` and the original command groups remain
available. Explicit project paths retain the original gateway semantics; they are
not silently changed to an ancestor. Current-project resolution walks only ancestors
and the existing registry snapshot. It chooses the nearest valid connector or
registry match, refuses duplicate entries and invalid nearest connectors, and
stops at unregistered nested manifests/repository boundaries. It never onboards,
registers or recursively scans a workspace. An explicit path resolves uncertainty.

Spaces and Unicode paths are supported. JSON is available on the existing global
`--json` flag. New summaries and inspection defaults emit no banners in JSON mode.
Operational errors use exit 1 (JSON error on stdout when selected, otherwise
stderr); argument errors use Clap's exit 2 and stderr. Project execution preserves
the child's exit code. The gateway's existing `run --json` does not isolate child
stdout into a separate JSON channel; use the child's own structured output in CI.

The `env` default delegates to existing environment status with process-local uv
no-cache/offline/no-download settings. An absent environment is reported without
creating a cache or materializing dependencies. Legacy `env status <path>` remains
available. Explicit project execution can update its normal leases and diagnostic
records; it preserves connector/lockfile contents and persistent environment policy.

`storage` retains the existing directory-report semantics for compatibility. It
can traverse a large directory; use `storage report <bounded-directory>` deliberately.
`doctor` retains existing checks, including GPU telemetry and CAS verification.
Neither `READY` nor tool discovery is stable-release or ecosystem certification.
`env ls`/`ps` audit environments; they are explicit management queries, not promised
constant-time startup operations. Inspection operations do not record their own
diagnostic events merely because they were invoked.

No shell profile or persistent PATH changes are made. Completion was investigated;
no handwritten partial completion grammar is installed. Full command completion
remains unqualified pending shell compatibility work and an approved generation
approach without unnecessary dependency churn.

See [command inventory](CLI_COMMAND_INVENTORY.md),
[terminal presentation and encoding](CLI_PRESENTATION.md),
[design decisions and limits](CLI_MODERNIZATION.md), and
[distribution preparation](../distribution/README.md).
