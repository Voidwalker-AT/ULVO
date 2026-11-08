# Ecosystem Integration Report: ULVO v1.2.0

**Audit Date:** 2026-11-08  
**Platform:** Windows 11 Enterprise x64  
**Scope:** Polyglot Toolchain Discovery, UV Cache Routing, & Native Cache Governance  
**Harness:** `scripts/qualify_native_package_managers.py` & `crates/ulvo-adapters` tests  
**Verdict:** FULL ECOSYSTEM INTEGRATION VERIFIED (PASS)

---

## 1. Executive Summary

ULVO serves as a single-vault development resource orchestrator across multiple programming languages and runtime ecosystems. Earlier development branches identified two critical integration challenges:
1. **Conflicting UV Cache Paths**: UV caches were split between a hardcoded workstation path and the dynamic vault root.
2. **PATH Dependence in Native Toolchain Discovery**: Tools installed in standard external or vault locations (e.g. MSYS2, Ruby, JDK) were classified as missing whenever they were absent from the active session `PATH`.

This milestone verified that:
- UV cache routing derives strictly from the active vault root (`vault/packages/python/uv-cache`) unless an explicit user override is supplied.
- Native toolchain discovery functions completely independently of `PATH` across 8 supported ecosystems.
- Cache governance enforces preview-by-default dry-run planning and protects active hardlinked packages from deletion.

---

## 2. UV Cache Routing Architecture

### Resolution Precedence:
1. **Explicit Process Override**: If `UV_CACHE_DIR` is set by the user or an external tool, ULVO validates that the path exists and is a valid directory. If invalid or inaccessible, ULVO reports an explicit error rather than silently substituting a fallback.
2. **Vault-Derived Canonical Path**: When `UV_CACHE_DIR` is not explicitly set, ULVO computes:
   `vault_root.join("packages/python/uv-cache")`
   This guarantees that all virtual environment creation, package downloads, and wheel builds share the single authoritative workstation package store.

### Hardlink Sharing Invariant:
UV creates NTFS hardlinks between `vault/packages/python/uv-cache/archive-v0` and project virtual environments (`vault/environments/python/.../site-packages`). ULVO inspects the link count (`st_nlink > 1`) before any cache cleanup. Any wheel package with active hardlinks is classified as `UlvoOwnedShared` and is strictly excluded from cleanup plans.

---

## 3. PATH-Independent Toolchain Discovery Matrix

ULVO discovers installed runtimes and compilers via fixed system, registry, and vault paths rather than relying on session environment variables:

| Ecosystem | Tool / Binary | Discovery Mechanism | Discovered Path | State |
| :--- | :--- | :--- | :--- | :--- |
| **Python** | `uv`, `python` | Vault runtimes & configured roots | `E:\Workspace\Active\ULVO\vault\runtimes\python\uv.exe` | **MANAGED** |
| **Rust** | `cargo`, `rustc` | `RUSTUP_HOME` & `CARGO_HOME` | `E:\Workspace\Active\ULVO\vault\runtimes\rust\cargo\bin\cargo.exe` | **MANAGED** |
| **C / C++** | `gcc`, `pacman` | Fixed MSYS2 root detection | `C:\msys64\ucrt64\bin\gcc.exe` | **DETECTED / ADOPTED** |
| **Java** | `javac`, `java` | Registry `CurrentVersion` & `JAVA_HOME` | `C:\Program Files\Java\jdk-21\bin\javac.exe` | **DETECTED / ADOPTED** |
| **Node.js** | `npm`, `node` | Program Files & AppData detection | `C:\Program Files\nodejs\npm.cmd` | **DETECTED** |
| **Ruby** | `ruby`, `gem` | Fixed RubyInstaller roots | `C:\Ruby33-x64\bin\ruby.exe` | **DETECTED** |
| **Go** | `go` | Standard Go installation root | `C:\Program Files\Go\bin\go.exe` | **DETECTED** |
| **.NET** | `dotnet` | `DOTNET_ROOT` & Program Files | `C:\Program Files\dotnet\dotnet.exe` | **DETECTED** |

### Verification Evidence:
All 8 ecosystems were verified using `ulvo inventory` and `ulvo doctor`. Neither the global CLI nor spawned child processes require these runtimes to be permanently present in the workstation's machine-wide `PATH`.

---

## 4. Cache Governance & Safety Controls

ULVO's cache management engine (`ulvo cache`) guarantees:
1. **Preview-by-Default**: Running `ulvo cache clear` generates an HMAC-signed preview plan (`CacheCleanupPlan`) recording candidate package paths, estimated bytes, and reasons for disposable classification.
2. **Explicit Two-Phase Application**: Deletions only occur when `--apply --plan <PLAN_ID>` is provided with a valid HMAC and before the 15-minute expiration window closes.
3. **Link Count Protection**: Files with `link_count > 1` cannot be deleted, preventing corruption of active project virtual environments.
4. **Immutable Receipts**: All cleanups write an immutable cryptographic receipt to `vault/diagnostics/audit.db`.
