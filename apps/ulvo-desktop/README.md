# ULVO desktop development

This is the existing Tauri control center with a React/TypeScript frontend and
shared Rust services. The application requires Windows WebView2 for native GUI
execution. It is optional for CLI use; this maintenance pass does not redesign it.

With already provisioned, locked frontend dependencies, run from this directory:

```text
npm run test:adoption
npm run build
```

The first command covers synthetic IPC/SSR behavior; the second checks TypeScript
and produces the frontend assets. Neither proves native window behavior. Rust
workspace tests include the desktop crate; native GUI acceptance remains a separate
owned-window workflow. Do not install or upgrade dependencies implicitly.

See [contributor/test entrypoints](../../CONTRIBUTING.md),
[architecture](../../docs/ARCHITECTURE.md), and
[historical artifact catalog](../../docs/HISTORICAL_ARTIFACTS.md).
