# ULVO Desktop Control Center Guide

`ulvo-desktop.exe` is a Tauri v2 desktop application providing visual visibility and control over your ULVO canonical vault, active sessions, native agent, and resource cleanup policies.

## Prerequisites

- Windows 10 or Windows 11 (x64)
- Microsoft Edge WebView2 Runtime (pre-installed on Windows 11)

## Launching the Desktop Control Center

- **Installed build**: Launch **ULVO Desktop** from the Start Menu or Desktop shortcut, or run `ulvo-desktop.exe` from your install directory.
- **Portable build**: Extract `ULVO-v1.4.0-windows-x64-portable.zip` and run `ulvo-desktop.exe` alongside `WebView2Loader.dll`, `ulvo.exe`, and `ulvo-agent.exe`.

## Primary Views

1. **Vault & Storage Overview**: Inspect canonical `ULVO_VAULT_ROOT` location, managed runtimes, and cache footprint.
2. **Active Sessions & Jobs**: Monitor running ephemeral sessions and inspect or close leased environments.
3. **Resource Catalog**: Search cached packages across Python/Rust/Node ecosystems, including ABI and CUDA/CPU variants.
4. **Native Agent & Maintenance**: View `ulvo-agent.exe` health, lease reconciliation status, and Retention Class (`A–H`) cleanup telemetry.

## Screenshots & Interactive GUI Verification Status

Real interactive desktop screenshots are **not** bundled yet because automated release verification runs in a non-interactive CLI session without fabricating or mocking GUI renders. Before publishing desktop screenshots to `docs/assets/screenshots/`, an interactive operator should verify:

- [ ] `ulvo-desktop.exe` launches cleanly with zero blank-screen or WebView2 errors.
- [ ] Vault overview displays the active canonical `ULVO_VAULT_ROOT` and runtime inventory.
- [ ] Resource catalog search renders multi-version entries and honest `metadata_validated` status.
- [ ] Agent status and maintenance controls respond cleanly at 1280×720 and 1920×1080.
