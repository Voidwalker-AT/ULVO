# Historical artifact catalog and repository structure

Historical evidence is retained at its existing paths. There is no bulk directory
move, history rewrite or deletion of prior release proof in this maintenance pass.
The separation is explicit in this catalog and the maintained entrypoints in
[CONTRIBUTING](../CONTRIBUTING.md), rather than compatibility wrappers around renamed
scripts. Existing documentation and release references continue to resolve.

| Area | Role | Maintenance decision |
|---|---|---|
| `crates/`, `apps/ulvo-desktop/src`, `src-tauri` | Maintained production and nearby Rust/unit tests | Keep the seven-crate/frontend layout; Tauri commands and platform APIs are dynamic/public boundaries |
| `crates/*/tests`, `tests/test_hardening.py`, `tests/repo_guard.py` | Maintained integration/security and repository guard checks | Preserve meaningful assertions; new repository-guard fixtures use ignored `tests/tmp` |
| `tests/validate.py`, `tests/validate_stage2_6.py`, `tests/report.py` | Stage-specific functional/reporting harnesses | Retain for reproducibility; inspect assumptions before use on later source |
| `docs/PHASE0_*`, `docs/STAGE2_*`, old readiness/decision records | Dated development reports | Do not overwrite their dependency tables with today's lock; historical report tests pin its actual historical revision |
| `docs/evidence/` | Prior command logs, screenshots, inventories and safety evidence | Retain immutably, including empty stderr files that represent distinct command results |
| `docs/evidence/hardening-20261016/guard-case*`, `relocated*` | Previously tracked generated guard-test artifacts | Retain as historical evidence; stop generating new fixtures alongside them |
| `scripts/test-*` GUI, project, provisioning and retirement harnesses | Mixed acceptance/security/operational history | Literal references, assertions and side effects reviewed; no blanket removal based on stage/date/name |
| `scripts/benchmark-*`, `measure-*`, `generate-*` | Historical/operational measurement entrypoints | Keep original destinations and review before use; script similarity is not equivalent benchmark coverage |
| `scripts/output/` | Ignored private run evidence and diagnostic scratch work | Never move private logs into public tracked directories; do not erase existing evidence or prune caches |
| `target/`, frontend `dist/`, `node_modules/` | Ignored generated build/dependency output | Regenerable in principle, but not deleted by this mission |
| `vault/`, installed `bin` binaries, release `dist/` | Protected workstation/install/release data | Not repository cleanup targets |
| `legal/`, `distribution/`, packaging/install scripts | Redistribution and release tooling | Keep notices, immutable hashes and existing approval boundaries; legal review remains pending |

## Verified small removals

The unused starter logos `apps/ulvo-desktop/src/assets/react.svg` and
`apps/ulvo-desktop/public/tauri.svg` had no tracked source/document/build references.
Their removal passed frontend type checking, all nine Adoption behavior tests and
the production frontend build. The actual HTML favicon `public/vite.svg` is retained
because `index.html` references it. Production icons and GUI source are unchanged.

The before-inventory contains 416 tracked files. The detailed private maintenance
evidence records every file's category/hash, references, history and decision.
Byte-identical files are not automatically redundant: separate expected stderr
results, repeated sentinel fixtures and versioned reports can encode different
assertions or provenance. No safety test or historical result was deleted solely
because its bytes match another file.

## Test consolidation without reduced assertions

Repository safety fixtures now share the existing guarded `tests/tmp` output area.
Containment, missing-sentinel, reparse/collision, ignore-rule and dependency-table
assertions remain. The exact seven-member workspace guard replaces its obsolete
four-member expectation and has an additional wrong-workspace negative control.
The Phase 0 table is checked against all 41 packages in its recorded historical
lock at `ba94498505305a0e8e2d022f1fdb6edb7ea6b0f9`; it is not rewritten or compared
to the unrelated current Tauri lock. These are corrected contracts, not skipped tests.

No dependency removal was proved safe in this pass. Direct declarations, public
APIs, platform gates, Tauri plugins/handlers and frontend imports were reviewed;
compiler results support the audit but are not proof of an unused dependency.
Lockfiles and package manifests remain unchanged. No physical disk reclamation
claim follows from deleting a tracked SVG or reorganizing test output.
