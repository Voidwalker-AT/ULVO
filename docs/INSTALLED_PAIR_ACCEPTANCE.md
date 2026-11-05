# CLI/agent acceptance and command-binding regression

`scripts/test-installed-pair-acceptance.ps1` promotes the reviewed acceptance
workflow into maintained source. Its helpers use specific names, including
`Invoke-UlvoCliAcceptance`. Before invoking an executable it audits every helper
with `Get-Command -All`: exactly one function from this script must resolve, and
the CLI helper must expose the expected parameters. The audit does not dispatch
other helpers before proving their identities; its own function object is invoked
directly so a shadowing alias is rejected too. Built-in aliases remain intact.

The script preserves raw stdout/stderr and actual native exit codes. Unexpected
native exits throw with their exit code attached; the top-level script propagates
that code. It retains native process handles across restart/stop and requires
observed exit zero. The companion `verify-agent-instance.py` independently checks
process creation/image, file/vault identities, connected TCP owner and authenticated
operational instance status. It never starts/stops processes or creates credentials.

Both candidate hashes are frozen in the harness. No executable is rebuilt or
installed by it. Do not use this acceptance script to perform binary replacement.
Keep the old GUI closed and do not use its legacy agent controls.

## Qualification before deployment

Use the existing managed Python and explicit fresh evidence paths. For each
PowerShell version, create an owned installation under `scripts/output` containing
the frozen pair in `bin`, an empty fixture vault/registry, installation preferences,
a synthetic connector and `.owned-ulvo-acceptance-fixture` containing
`owned-test-only`. Scope PATH to that fixture's `bin` **in the child test process
only**; use an absent child `ULVO_CONFIG_ROOT` within the fixture so installed
preferences resolve the fixture vault. Never alter persistent PATH or aliases.

Run the regression with:

```powershell
& $Shell -NoProfile -File scripts/test-acceptance-command-resolution.ps1 `
  -AcceptanceScript $AcceptanceScript -Installation $Fixture `
  -EvidenceDirectory $FreshRegressionOutput -PythonExecutable $ExistingPython
```

Separate fresh runs with `-InjectCollision` and `-UnexpectedExit` respectively
verify pre-invocation refusal of a new test-owned alias and exact exit-code 2
propagation. `-CollisionHelper Get-UlvoAcceptancePathKey` and
`-CollisionHelper Assert-UlvoAcceptanceCommandResolution` exercise the other
pre-invocation guard boundaries. The collision alias exists only in its negative-control process;
the built-in `cli` alias is never removed or changed. Direct executable baselines
must independently match captured version stdout and invalid-command stderr.
The regression also verifies simultaneous stdout/stderr and exit 7 through an
existing Python executable, traces command discovery, and checks unrelated content
and the preloaded built-in alias table remain unchanged.

Run full fixture acceptance with:

```powershell
& $Shell -NoProfile -File scripts/test-installed-pair-acceptance.ps1 `
  -Root $Fixture -ProjectPath $SyntheticProject -Output $FreshAcceptanceOutput `
  -Python $ExistingPython -Fixture
```

Fixture mode requires the marked boundary and confines project inspection to it.
It tests global-style fixture resolution, normal/JSON output, default/explicit
vault selection, actual endpoint publication, authenticated startup/status,
duplicate handling, restart and observed shutdown. Wrapped human-readable paths
are rejoined only at table continuation indentation; JSON separately verifies the
canonical vault. Fixture mode does not execute CrossModalLab or provision runtimes.

`-LibraryOnly` is for the regression to load the same functions without executing
acceptance. `-ValidateOnly` checks binding/argument quoting; it is insufficient
qualification by itself. All output directories must be fresh, and evidence is
retained. No test failure authorizes a forced stop or deletion.

## Production approval boundary

The production invocation omits `-Fixture`, requires the repository installation
root, and retains the existing CrossModalLab runtime checks. It may run only after
explicit approval of a fresh two-file transaction and its rollback plan. The plan
must bind this script, regression, witness and any controller by hash, as well as
current native file identities, frozen binaries, fresh staging/rollback files and
a fresh journal. A consumed plan must not be replayed or edited in place.

The binary source remains `e9373b5a6f71d01947a44e038f81b662ddeb90df`; a later
harness-only commit must be recorded separately from binary provenance. No Rust
rebuild, GUI update, public release, live reconciliation or cleanup is implied.
