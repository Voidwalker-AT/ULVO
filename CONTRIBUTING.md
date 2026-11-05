# Contributing to ULVO

Keep the existing seven-crate workspace and frontend layout. Read the applicable
workspace instructions, check Git status, and preserve user changes, installations,
vaults, project connectors, locks and release/evidence archives before testing.
Do not run historical migration, retirement, provisioning or cleanup scripts merely
because their names contain `test`. Some are machine-specific operational harnesses.

## Maintained entrypoints

| Category | Entrypoint | Scope / side effects |
|---|---|---|
| Rust unit and integration | `cargo test --offline --locked --workspace -- --test-threads=1` | All seven members; serialize shared host/CIM fixtures and use isolated TEMP/TMP |
| Workspace wrapper | `scripts/run-workspace-tests.ps1 [-VaultRoot <existing-vault>]` | Repository-relative default Cargo suite; PowerShell-context CIM qualification remains blocked |
| Repository guard | `python -m unittest discover -s tests -p test_hardening.py -v` | Requires Python 3.11+ and Git; fixtures go to ignored `tests/tmp` |
| CLI executable acceptance | `python scripts/test-cli-modernization.py --help` | Existing managed Python/project required; explicit binary/vault/project/output paths; bounded CUDA and selected real-project tests |
| CLI presentation contracts | `python scripts/test-cli-presentation.py --help` | Isolated synthetic fixture, color/JSON/width/alias checks; optional comparison binary; no runtime installation |
| Vault resolution | `python scripts/test-root-resolution.py --help` | Isolated installed/Cargo layouts, precedence, missing-root refusal; optional desktop error-path check |
| Agent lifecycle security | `python scripts/test-agent-lifecycle.py --help` | Windows owned fixtures, retained-handle identity, sentinel survival, readiness/port faults and legacy-agent rejection; see `docs/AGENT_LIFECYCLE.md` |
| CLI/agent acceptance binding | `scripts/test-acceptance-command-resolution.ps1` and `scripts/test-installed-pair-acceptance.ps1 -Fixture` | Real frozen executables in owned installations, both PowerShell versions, alias refusal/streams/exit codes and lifecycle; see `docs/INSTALLED_PAIR_ACCEPTANCE.md`; production invocation requires a separately approved fresh transaction |
| Frontend unit/IPC behavior | `npm run test:adoption` in `apps/ulvo-desktop` | Nine focused synthetic IPC/SSR tests; not native UI observation |
| Frontend compile | `npm run build` in `apps/ulvo-desktop` | Existing locked dependencies; writes generated frontend dist |
| Portable archive acceptance | `python scripts/verify-beta-distribution.py --help` | Explicit immutable archive/reference; isolated setup, CLI/agent and preservation checks |
| Installer security | `scripts/test-provision-rust-windows.ps1`, `scripts/test-installer-lifecycle.ps1` | Review source/parameters and isolate destinations before execution; not automatically run on a live installation |
| Registry/lifecycle/IPC safety | Rust tests near modules and `crates/*/tests` | Keep containment, ownership, reparse, atomicity, interrupted-transaction and liveness assertions |
| GUI native acceptance | Reviewed GUI harnesses in `scripts/test-*gui*.ps1` | Explicit desktop ownership required; see historical catalog before running |
| Performance | CLI measurement evidence and reviewed `scripts/benchmark-*.ps1` | Run only scoped workloads; distributions, cold/warm distinctions and physical allocation are separate claims |

Use the project's existing managed dependencies. Do not run dependency upgrades or
install tools to obtain a green result. For a fresh clone without cached dependencies,
offline tests can be blocked; report that condition rather than changing locks.
Never prune the shared vault or cache as part of testing.

## Evidence and history

New fixture/output data belongs in ignored `tests/tmp` or `scripts/output`, never
in tracked historical evidence. Preserve old reports at their original paths so
published references remain auditable. [The historical catalog](docs/HISTORICAL_ARTIFACTS.md)
distinguishes these from maintained code. Detailed old reports are dated evidence,
not a certification of the current source or every supported platform.

Record the command, source/binary identity, exit, duration and raw output. A timeout,
failed child probe or incomplete run is not a pass. Environment reclamation must
stop on incomplete process inspection. Do not remove or skip a failing safety test.
Preserve failure output separately from a corrected rerun. Keep credentials,
machine inventories and private project evidence out of new tracked documentation.

For ongoing CLI changes, see [daily CLI behavior](docs/CLI_DAILY.md) and
[the source-derived command inventory](docs/CLI_COMMAND_INVENTORY.md). Stable release
qualification and legal acceptance remain separate gates. Do not push, merge, tag
or publish without authorization.

The direct serial Cargo recipe passed in the maintenance run. Both default and
experimental serial PowerShell-wrapper runs produced CIM timeouts, so serialization
alone does not establish the cause. The wrapper keeps ordinary Cargo scheduling
and propagates failures; its host-context qualification remains blocked. Explicit
registry/IPC concurrency assertions remain intact. Keep timeout failures visible
rather than increasing deadlines to obtain green output or filtering lifecycle checks.

The historical-report guard uses the pinned report-era commit from Git history.
A shallow clone or exported source archive may lack it; report that check as blocked
and obtain the required history through a separately authorized workflow rather
than fetching implicitly or weakening the assertion.
