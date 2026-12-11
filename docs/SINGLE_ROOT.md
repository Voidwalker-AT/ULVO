# Installation and vault resolution

ULVO resolves its resource root in this order: explicit CLI option, process-local
`ULVO_VAULT_ROOT`, user `preferences.json`, installation preferences, proven
existing installation vault, then the first-run user-data default. `--config-root`
and `ULVO_CONFIG_ROOT` select the user configuration directory; they do not
implicitly select a different vault. Invalid preferences fail closed, including
when an explicit vault override is supplied.

Installation preferences live in `<installation>/config/preferences.json` and
use the supported `vault_path` field (an absolute path). User preferences take
precedence. Vault-local `config/preferences.json` contains service preferences;
it is not a replacement for bootstrap configuration.

For executables in `<installation>/bin`, resolution preserves the existing
installation lookup. Standard Cargo `<installation>/target/release` and
`target/debug` builds also check that installation, after their original lookup.
Only installation preferences or an existing `vault/registry/vault_registry.json`
establish that fallback. ULVO does not search arbitrary working-directory
ancestors. Custom Cargo target directories require an explicit override or
persisted configuration. No workstation drive or user name is embedded in this
contract.

A missing vault explicitly selected by persisted user or installation preferences
is an error: reconnect its volume, correct those preferences, or select the
intended existing root explicitly. Resolution never creates a replacement vault.
Explicit CLI/environment paths may select a new location for intentional setup;
inspection still must not create it. An unconfigured first run retains the
portable user-data default. Desktop startup now exits with configuration error
code 2 before services are constructed if resolution fails; the error is emitted
to stderr (a GUI-only launch may require a terminal to read it).

## Existing installations and deployment

These changes take effect only in newly built executables. Older installed
executables retain their original fallback behavior. Qualifying a new CLI does
not authorize updating the installed desktop or background agent. Explicit
process-local overrides remain available without persistent PATH changes.

The root installer swaps a whole installation directory. It is not a qualified
CLI-only updater for a source checkout that also contains a live vault. Command
registration creates gateways and intentionally refuses in-place updates. Do
not invoke either mechanism as an improvised single-file update.

Before deployment, record executable identity and source provenance, verify a
rollback copy, check running processes and existing agent compatibility, and
obtain approval for the exact operation. If no qualified transactional CLI-only
replacement mechanism exists, deployment remains blocked. Do not rename or
replace a working installation merely because a candidate passes tests.

Secondary vaults, browser profiles, external runtimes and caches remain separate
resources until ownership, consumers, compatibility and rollback are reviewed.
NTFS file identities, not directory byte sums, determine shared physical data;
unseen hardlinks and inaccessible metadata are uncertainties, not free space.

## Authoritative Environment Variable Reconciliation (v1.4.0)

ULVO reconciles `ULVO_VAULT_ROOT` (canonical) and legacy aliases `ULVO_VAULT` /
`ULVO_VAULT_PATH` through a single authoritative resolver (`ulvo_adapters::resolve_paths`).
If multiple vault environment variables are set to distinct normalized paths and no
explicit `--vault-root` CLI override is provided, ULVO fails closed with a configuration
conflict error rather than silently picking one or creating a fallback vault. CLI,
background agent, and Desktop backend all normalize startup process state to
`ULVO_VAULT_ROOT` and `ULVO_CONFIG_ROOT` without mutating user or machine environment
variables.
