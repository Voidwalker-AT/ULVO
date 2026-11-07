# ULVO Integrated Ecosystem Architecture & Governance Model

**Document ID:** `ARCH-INTEGRATED-ECOSYSTEM-20261108`  
**Repository:** `E:\Workspace\Active\ULVO`  
**Vault Root:** `E:\Workspace\Active\ULVO\vault`  
**Date:** 2026-11-08  
**Status:** QUALIFIED & ADOPTED  

---

## 1. Executive Summary & Design Principles

ULVO coordinates polyglot development runtimes, toolchains, and package managers across the workstation.
The primary directive of ULVO's integrated ecosystem model is:
> **ULVO coordinates and governs resources; it does not replace native package managers.**

Dependency resolution, lockfile generation, and package installation semantics are owned exclusively by their respective native package managers:
- **Python:** `uv` / `pip`
- **Node.js:** `npm` / `pnpm` / `yarn`
- **Rust:** `cargo` / `rustup`
- **Java / JVM:** `mvn` / `gradle`
- **Ruby:** `gem` / `bundler`
- **C/C++:** `pacman` (MSYS2) / `gcc`
- **Go:** `go modules`
- **.NET:** `nuget` / `dotnet`

ULVO establishes an authoritative, reference-aware, and storage-efficient layer beneath these tools to eliminate physical duplication via hardlinks, manage lifecycle dormancy, and enforce cross-project protection.

---

## 2. Unified Resource Lineage Model

ULVO connects resources through an explicit, hierarchical 7-layer lineage:

```mermaid
graph TD
    P["1. PROJECT<br>(CrossModalLab, AstraRun, ULVO)"] --> E["2. ENVIRONMENT<br>(Managed Virtualenv, Target Profile)"]
    E --> R["3. RUNTIME<br>(CPython 3.11.16, Rust 1.96.0-gnu, Temurin JDK 21)"]
    E --> PM["4. PACKAGE MANAGER<br>(uv 0.13.1, cargo 1.96.0, npm 24)"]
    PM --> PC["5. PACKAGE CACHE<br>(uv-cache/archive-v0, cargo/registry)"]
    PC --> SR["6. SHARED RESOURCE<br>(Authoritative Package Store via Hardlinks)"]
    SR --> AC["7. ACTIVE CONSUMERS<br>(Projects, Daemons, Test Suites)"]
```

### Layer Definitions & Invariants
1. **PROJECT:** The source repository containing code, `.ulvo/manifest.toml`, and package manager lockfiles (`requirements.lock`, `Cargo.lock`, `package-lock.json`).
2. **ENVIRONMENT:** The project-isolated execution boundary (e.g. `vault\environments\python\env_crossmodallab_260321b07610`). Must remain strictly isolated.
3. **RUNTIME:** The underlying language interpreter, compiler, or virtual machine (e.g. `vault\runtimes\python\cpython-3.11.16-windows-x86_64-none`). Runtimes are immutable and read-only.
4. **PACKAGE MANAGER:** The authoritative native tooling executing resolution and builds.
5. **PACKAGE CACHE:** The native content-addressable wheel/artifact cache (e.g. `archive-v0`).
6. **SHARED RESOURCE:** Deduplicated physical storage where identical read-only package files are linked to virtual environments via NTFS hardlinks.
7. **ACTIVE CONSUMERS:** Explicit list of projects depending on that resource. Deletion is blocked whenever active consumers > 0.

---

## 3. Polyglot Ecosystem Topology

| Ecosystem | Runtime Location | Toolchain / Manager | Cache / Store Location | ULVO Role |
| :--- | :--- | :--- | :--- | :--- |
| **Python** | `vault\runtimes\python\cpython-3.11.16` | `uv` (`0.13.1`) / `pip` | `vault\packages` & `uv-cache` | Hardlinked deduplication, venv isolation |
| **Rust** | `vault\runtimes\rust\rustup\toolchains\1.96.0` | `cargo` (`1.96.0`) | `vault\runtimes\rust\cargo` | Target retention policy, incremental pruning |
| **C/C++** | `vault\toolchains\msys2` | `pacman` / `gcc` | `msys2\var\cache\pacman` | GNU runtime support for Rust/Python C-extensions |
| **Node.js** | `C:\Program Files\nodejs` | `npm` / `pnpm` / `yarn` | `C:\Users\hp\AppData\Local\npm-cache` | Cache integrity verification, npx pruning |
| **JVM** | `C:\Program Files\Eclipse Adoptium\jdk-21` | Maven / Gradle | Host `.m2` / `.gradle` | Runtime discovery and JAVA_HOME routing |
| **Ruby** | `C:\Ruby40-x64` | `gem` / `bundler` | Host gem cache | MSYS2 UCRT runtime bridge |
| **Go** | `C:\Program Files\Go` | `go` (`1.26.5`) | `GOPATH\pkg\mod` | Go module discovery |
| **.NET** | `C:\Program Files\dotnet` | `dotnet` (`10.0.403`) | Host NuGet cache | CLI/SDK registration |
| **VS Code** | `E:\Migrated_C_Drive\.vscode` | VS Code Extension Mgr | `E:\Migrated_C_Drive\.vscode\extensions` | Persistent dormancy switching, NTFS compression |

---

## 4. Minimum Metadata Architecture (Anti-Bloat Invariant)

In accordance with operator instructions (*"Do not create a large per-file database unless the existing architecture demonstrably requires it"*), ULVO enforces:
1. **Lightweight Project Registry:** Maintained in `vault\registry\projects.json` storing only project canonical paths, connector status, and primary environment IDs.
2. **Local Project Connectors:** Maintained in each project's `.ulvo\manifest.toml` declaring runtime constraints, package manager name, and quiescence retention rules.
3. **Receipt-Based Audit Logging:** Every cache cleanup or migration operation writes an atomic receipt to `vault\config\logs\operations\*.json` storing operation ID, plan ID, bytes removed, and drive delta.
4. **Filesystem as Source of Truth:** NTFS hardlink metadata (`st_nlink`, `st_ino`) provides true physical allocation without requiring duplicate SQLite tracking of hundreds of thousands of individual files.

---

## 5. Architectural Non-Interference Guarantees

- **No Overwriting Native Lockfiles:** ULVO never alters `requirements.lock`, `Cargo.lock`, or `package-lock.json`.
- **No In-Place Modification of Shared Packages:** Files in `vault\packages` are treated as immutable content-addressable blobs. If an environment modifies a file, it must break the hardlink (copy-on-write).
- **Graceful Quiescence & Rollback:** Environments flagged with `allow_reclaim_on_quiescence = false` (such as `CrossModalLab`) are strictly protected from automatic pruning.
