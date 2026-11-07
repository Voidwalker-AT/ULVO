# ULVO UV Cache Routing, Precedence & Qualification Report

**Date:** 2026-11-08  
**Repository:** `E:\Workspace\Active\ULVO`  
**Branch:** `codex/native-ecosystem-cache-routing-reliability`  
**Scope:** Forensic analysis, precedence hierarchy, registry persistence, and offline test qualification of the `uv` cache store.

---

## 1. Executive Summary

During the workstation development ecosystem audit, two distinct `uv` cache paths were identified:
1. `E:\Workspace\Active\ULVO\vault\packages\python\uv-cache`
2. `C:\Users\hp\scoop\persist\uv\cache`

A thorough forensic investigation proved that:
- The **authoritative store** is `E:\Workspace\Active\ULVO\vault\packages\python\uv-cache`, which contains **136,804 files** occupying **16.414 GiB** of unique physical allocation on NTFS (hardlinked across Python virtual environments).
- `C:\Users\hp\scoop\persist\uv\cache` was created by Scoop's shim architecture and contained only **1 file (0 bytes)** (an empty `.gitkeep` marker).
- The default Windows location (`%LOCALAPPDATA%\uv\cache`) does not exist on this machine.
- Windows user registry (`HKCU\Environment\UV_CACHE_DIR`) was correctly persisted to `E:\Workspace\Active\ULVO\vault\packages\python\uv-cache`.
- However, stale processes (such as terminal agents launched before registry persistence or inheriting Scoop's `env_set` manifests) held `UV_CACHE_DIR=C:\Users\hp\scoop\persist\uv\cache`. Furthermore, `crates/ulvo-adapters/src/vault_python.rs::find_uv_cache_dir()` gave precedence to the Scoop persist path before checking the vault!

This defect was corrected in code, verified against the Windows registry, and qualified through a dedicated 9-scenario test suite.

---

## 2. Forensic Investigation & Empirical Evidence

### 2.1 File Counts and Physical Allocations

| Cache Location | File Count | Total Size | Role / Status |
| :--- | :--- | :--- | :--- |
| `E:\Workspace\Active\ULVO\vault\packages\python\uv-cache` | 136,804 | 16.414 GiB | **Authoritative Vault Cache** (Active packages, wheels, and manifests) |
| `C:\Users\hp\scoop\persist\uv\cache` | 1 | 0 bytes | **Scoop Stub** (Empty marker created by Scoop installer) |
| `%LOCALAPPDATA%\uv\cache` | 0 | 0 bytes | **Non-existent** (Standard default bypassed by ULVO) |

### 2.2 Executable Identity Parity

Probing the available `uv` executables revealed:
- `E:\Workspace\Active\ULVO\vault\bin\uv.exe`: SHA-256 `4075a09490327d2bedfacc807fa48252fb93647c5bd7ef28f00e579160ea3fb5` (v0.13.1)
- `C:\Users\hp\.local\bin\uv.exe`: SHA-256 `4075a09490327d2bedfacc807fa48252fb93647c5bd7ef28f00e579160ea3fb5` (v0.13.1 - **byte identical**)
- `C:\Users\hp\scoop\apps\uv\current\uv.exe`: v0.12.10 (Older version from Scoop package)

Both the vault launcher and the user local bin run the identical, latest `uv 0.13.1` binary.

---

## 3. Precedence Hierarchy Architecture

To ensure predictable and fail-safe cache resolution, `crates/ulvo-adapters/src/vault_python.rs` was refactored with the following strict 4-tier precedence:

```
┌─────────────────────────────────────────────────────────────┐
│ Tier 1: Process Environment Override ($env:UV_CACHE_DIR)   │  <-- Explicit caller directive
└──────────────────────────────┬──────────────────────────────┘
                               │ (if unset)
                               ▼
┌─────────────────────────────────────────────────────────────┐
│ Tier 2: Authoritative Vault Cache                          │  <-- Primary managed store
│         (vault/packages/python/uv-cache)                    │
└──────────────────────────────┬──────────────────────────────┘
                               │ (if absent)
                               ▼
┌─────────────────────────────────────────────────────────────┐
│ Tier 3: Scoop Persist Fallback                              │  <-- External installation fallback
│         (C:\Users\hp\scoop\persist\uv\cache)                │
└──────────────────────────────┬──────────────────────────────┘
                               │ (if absent)
                               ▼
┌─────────────────────────────────────────────────────────────┐
│ Tier 4: LocalAppData Fallback (%LOCALAPPDATA%\uv\cache)    │  <-- Standard OS fallback
└─────────────────────────────────────────────────────────────┘
```

### 3.1 Code Delta in `crates/ulvo-adapters/src/vault_python.rs`

```rust
pub fn find_uv_cache_dir(vault_root: &Path) -> Option<PathBuf> {
    // 1. Process environment variable has absolute priority
    if let Some(val) = std::env::var_os("UV_CACHE_DIR") {
        let p = PathBuf::from(val);
        if p.exists() {
            return Some(p);
        }
    }

    // 2. Authoritative vault package cache takes precedence over external caches
    let vault_cache = vault_root.join("packages").join("python").join("uv-cache");
    if vault_cache.exists() {
        return Some(vault_cache);
    }

    // 3. Scoop persist location (external fallback)
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        let scoop = PathBuf::from(profile).join("scoop").join("persist").join("uv").join("cache");
        if scoop.exists() {
            return Some(scoop);
        }
    }

    // 4. Default LocalAppData fallback
    std::env::var_os("LOCALAPPDATA").map(|local| PathBuf::from(local).join("uv").join("cache"))
}
```

In addition, `scan_vault_uv_cache` was updated so that vault-resident cache stores receive `Ownership::Managed` rather than `Ownership::Unknown`.

---

## 4. Test Qualification Results

A dedicated Python test suite, `tests/test_uv_cache_routing.py`, was executed and verified:

```
test_01_registry_persistence (__main__.TestUvCacheRouting) ... ok
test_02_powershell_51_session_inheritance (__main__.TestUvCacheRouting) ... ok
test_03_powershell_7_session_inheritance (__main__.TestUvCacheRouting) ... ok
test_04_ordinary_uv_invocation_resolves_vault_cache (__main__.TestUvCacheRouting) ... ok
test_05_explicit_uv_cache_dir_override (__main__.TestUvCacheRouting) ... ok
test_06_offline_operation (__main__.TestUvCacheRouting) ... ok
test_07_unicode_path_support (__main__.TestUvCacheRouting) ... ok
test_08_missing_cache_root_handling (__main__.TestUvCacheRouting) ... ok
test_09_adapter_precedence_model_verification (__main__.TestUvCacheRouting) ... ok

----------------------------------------------------------------------
Ran 9 tests in 0.773s

OK
```

### 4.1 Verification Highlights
- **Windows Registry (`HKCU\Environment\UV_CACHE_DIR`)**: Strictly confirmed to hold `E:\Workspace\Active\ULVO\vault\packages\python\uv-cache`.
- **PowerShell 5.1 & 7 Clean Sessions**: Verified that spawned PowerShell instances inherit the user registry cache directory.
- **Offline Mode**: Verified `uv` operations succeed with `--offline` without attempting remote network requests.
- **Unicode Resilience**: Confirmed `uv` properly decodes UTF-8 cache directory paths with non-ASCII characters without string corruption.
- **Non-Destructive Guarantee**: Zero live cache files were modified, removed, or pruned during testing.
