# Distribution preparation — not published

The WinGet and Scoop manifests pin the **existing public beta.1** URL and checksum.
They do not distribute the newer CLI development binary or imply stable approval.
The November notice-amended ZIP is review evidence; human native redistribution
acceptance is still pending. Do not submit these manifests until the release owner
accepts a redistribution basis and chooses an approved immutable asset.

Both official JSON schemas validate these manifests. The JSON-formatted WinGet
file is YAML-compatible and has passed `winget validate --manifest distribution/winget`
without warnings. The public GitHub ZIP was downloaded and its SHA-256 checked:
`5a79658c8098ea82cc72d7090d7f14ec67ef64f074c4c1511e88de35da2fc3a3`.
This proves artifact identity; it does not resolve legal review or clean-machine
installation. Neither channel was installed, submitted or made publicly discoverable.

The archive/portable WinGet manifest exposes `bin/ulvo.exe` as `ulvo`; it invokes
no root installer. Scoop also exposes the native CLI without an install script.
Keep the user vault outside package-manager version directories: package removal
must not remove runtime/dependency data. The published full portable ZIP includes
the optional desktop; a future CLI-only asset requires its own provenance and
qualification. Do not silently repack the existing beta or substitute its hash.

## Portable CLI and command exposure

Extract the complete approved portable archive to a writable user directory.
The CLI runs independently of the GUI with no globally installed Python, Node,
Rust or GCC. WebView2 is a desktop prerequisite only. Use the executable's full
path or select its `bin` directory in a single shell session. No administrative
privilege or machine PATH change is required.

`scripts/Register-UlvoCommand.ps1` is a **PREPARED, NOT QUALIFIED** convenience
workflow. It requires an explicit executable SHA-256 and a chosen command directory,
creates an owned same-volume hardlink and an ownership receipt, and refuses
overwrites, reparse paths, cross-volume copies and checksum mismatches. `-Remove`
removes only the reviewed command link/receipt and preserves source/vault data.
It does not edit PATH. Choose the command directory in a session yourself; this
mission does not run registration against an actual user command directory.

Do not modify a hardlinked executable in place: all links share those bytes.
Remove registration before applying an independently verified version. Updates,
concurrent/running-binary replacement and interrupted registration recovery are
not qualified. A partial registration without a valid receipt requires manual
review; the script deliberately avoids speculative deletion. Fresh shell tests
timed out on this host, so script inspection is not presented as runtime acceptance.

## Update checking and safe manual upgrades

The **PREPARED** `scripts/Check-UlvoUpdate.ps1 -Channel beta -Version v1.2.0-beta.1`
reads only the official GitHub release API, requires a versioned asset URL and a
SHA-256 metadata digest, and returns JSON. `stable` selects a published stable
release; `beta` selects a pre-release from a bounded response. It reports that no
artifact was downloaded/verified and no installation changed. Binary version1.2.0
alone cannot identify the installed beta tag; version ordering is not fabricated.
PowerShell runtime qualification of this checker is still pending.

There is no automatic apply operation. For a later owner-approved update, retain
the verified old installation, stage a different version directory, independently
verify its archive checksum/provenance and tests, stop only owned processes through
their normal lifecycle, then select the new command path explicitly. Keep the vault
and configuration separate and retain the previous directory for rollback. No
atomic upgrade/rollback guarantee is claimed and no update was applied here.

## External channel gates

WinGet community submission requires a reviewed PR, automated/manual policy checks,
sandbox installation testing and eventual public indexing. Client schema validation
is only a preparation gate. Split into the repository's preferred multi-file layout
if its current review policy requires it. No community availability is claimed.
Scoop would require an explicitly authorized maintained bucket; no user bucket or
installation was modified. No unreviewed remote install scripts were executed.

Sources checked for this preparation:

- [WinGet manifest documentation](https://learn.microsoft.com/windows/package-manager/package/manifest)
- [WinGet repository submission and validation](https://learn.microsoft.com/windows/package-manager/package/repository)
- [WinGet singleton 1.9 schema](https://github.com/microsoft/winget-cli/blob/master/schemas/JSON/manifests/v1.9.0/manifest.singleton.1.9.0.json)
- [Scoop manifest reference](https://github.com/ScoopInstaller/Scoop/wiki/App-Manifests)
- [Scoop official schema](https://github.com/ScoopInstaller/Scoop/blob/master/schema.json)
