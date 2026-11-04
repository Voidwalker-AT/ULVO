# CLI modernization decisions and qualification boundaries

The implementation is CLI-only. Source baseline is
92dc8713d8a27a01183f0aa8fb13e1c83ad04833, the published beta.1 source. The dedicated
branch is codex/cli-first-modernization. Existing untracked root files, installed
binaries, connectors, locks, previous distribution archives and vault resources
are preserved. No dependency or lockfile upgrade is needed.

## Decisions

- Reuse the existing parser, registry loader, inspection, environment status and
  execution handlers. Keep convenience resolution in the CLI, preserving desktop
  behavior and shared ownership/lifecycle rules.
- Add optional command defaults plus `ls`, `info`, `ps`, inventory's visible `tools`
  alias and environment audit's visible `ls` alias. Keep all previous command forms,
  including explicit-path execution without `--`.
- Use the read-only registry loader directly for `ls`, because the service's legacy
  list method scans/syncs on an empty registry. Do not change the desktop service.
- Inspect with the discovery inspector rather than constructing a Python/uv
  orchestrator. Non-Python project inspection must not require uv.
- Current resolution compares canonical registry path strings with complete path
  equality, normalizing Windows extended prefixes/case. It does not stat every
  project on potentially unavailable disks. Duplicate nearest matches fail closed.
- A negative test found that ordinary environment status can make uv persist
  interpreter cache metadata in a fresh vault. The daily default supplies uv's
  process-local no-cache/offline/no-download settings to avoid that write.
- Preserve diagnostic history for execution/management; stop self-logging ordinary
  inspections. No agent or network request is needed for local daily status.
- Keep existing storage and doctor semantics rather than change script contracts.
  Do not invent new reclamation shortcuts or expand supported lifecycle policies.

## Rejected or deferred alternatives

- No new CLI framework, abbreviations framework, dependencies or GUI redesign.
- No environment rematerialization merely to obtain a cold benchmark. This would
  consume storage and disturb the protected persistent CrossModalLab environment.
- No automatic shell-profile/PATH changes and no background service installation.
- A script-based runtime command wrapper was investigated but not adopted: it
  introduces shell startup overhead and codepage/argument-forwarding complications.
  The prepared registration script instead exposes the native executable by an
  owned same-volume hardlink, with no payload copy. Qualification of that script
  remains incomplete on this host; see distribution documentation.
- No full updater or `ulvo update apply`. Existing installation ownership and
  running-binary replacement do not provide a qualified atomic update/rollback
  contract. The prepared metadata checker does not download, compare development
  binary versions as beta identities, verify artifact bytes, install or apply.
- Chocolatey and Python wrappers add maintenance without resolving a current need.
  Cargo installation requires a Rust compiler and native GNU linker and therefore
  is not the primary consumer distribution path. None of these are implemented.

## Verification limits

The evidence package records actual parser/unit tests, independent executable
checks, CrossModalLab GPU/test execution, repeated benchmark samples, manifest
validation and failed shell/regression attempts. It distinguishes a passing CLI
workflow from stable-release readiness. Existing wide discovery/lifecycle tests
invoke host PowerShell/CIM; a broad run was manually bounded after repeated slow
CIM calls and did not finish. PowerShell 7's minimal fresh-session probe timed out.
Some Windows PowerShell file invocations also timed out before the instrumented
script printed its entry marker. These results do not qualify installation or
prove that all timeouts are caused by the proposed scripts.

Root installer acceptance, clean-machine testing, complete workspace regression,
fresh PowerShell 7 workflows, native legal acceptance, cold materialization and
installer/update rollback remain open gates. No stable release, tag, remote push
or published beta asset change is part of this mission.

## Ecosystem boundaries

| Ecosystem | Discovery / gateway | Managed project qualification in this mission |
|---|---|---|
| Python / uv | Existing connector and native dependency rules retained | Existing CrossModalLab environment, imports, CUDA and 19 tests actually executed |
| Rust / Cargo | Existing manifests and tool gateway retained; CLI built offline with pinned Cargo.lock | ULVO's Rust builds/tests exercised; arbitrary Rust project lifecycle not certified |
| C / C++ | Existing toolchain discovery and native gateway retained | No new toolchain installation or broad project acceptance |
| Node.js | Existing inventory/catalog/connector parsing retained | No new Node project build or environment acceptance |
| Go | Existing discovery/gateway retained | Not independently exercised for a project |
| Java | Existing discovery/gateway retained | Not independently exercised for a project |
| Ruby | Existing discovery/gateway retained | Not independently exercised for a project |

The existing project environment orchestrator is Python-oriented. Inspection of
other manifests or tool lookup alone is not proof of managed provisioning or full
project compatibility. Use native manifests/locks and explicit existing tool
gateway workflows; this mission does not force projects to one runtime version.
