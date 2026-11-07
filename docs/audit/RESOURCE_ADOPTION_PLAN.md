# ULVO Universal Development Resource Adoption Plan

**Status:** APPROVED FOR STAGED EXECUTION  
**Date:** 2026-11-07  
**Architecture:** Reference-Aware Toolchain Orchestration (Zero Relocation Drift)  
**Auditor:** Systems Architect & Engineering Lead  

---

## 1. Architectural Principles of Adoption

ULVO toolchain adoption is governed by three foundational rules:
1. **Adoption Without Physical Relocation**: A resource can be managed, sandboxed, and coordinated by ULVO without physically copying it into `vault/`.
2. **Preserve Host Application Integrity**: Never break Windows-managed installers, IDE integrations (IntelliJ, VS Code), or system registry bindings.
3. **Prevent Cross-Volume Cache Divergence**: Package managers must direct caches to the authoritative vault on Volume E: to enable NTFS hardlink deduplication.

---

## 2. Staged Adoption Strategy

```mermaid
flowchart TD
    subgraph HostC["Host Workstation (Drive C:)"]
        Adoptium["Adoptium JDK 21<br/>(JAVA_HOME)"]
        Ruby["Ruby 4.0.1<br/>(RubyInstaller)"]
        MSYS["MSYS2 UCRT64<br/>(C:\msys64)"]
        NVM["Node 24.15.0<br/>(NVM Symlink)"]
        ScoopUV["Scoop uv CLI"]
    end

    subgraph UlvoGateway["ULVO Orchestrator & Gateway"]
        Reg["Universal Toolchain Registry<br/>(toolchain_inventory.rs)"]
        EnvRouter["Environment Router & Sandboxing"]
        CacheCoord["Cache Directory Coordinator"]
    end

    subgraph VaultE["ULVO Vault (Drive E:)"]
        VaultUV["Authoritative uv-cache<br/>(vault/packages/python/uv-cache)"]
        SharedPool["Shared Packages Store<br/>(torch-2.6.0+cu124)"]
        VaultMSYS["Managed MSYS2 Toolchain"]
    end

    Adoptium -.->|Adopt as External Java SDK| Reg
    Ruby -.->|Adopt as External Ruby Runtime| Reg
    MSYS -.->|Unify with Vault MSYS2| Reg
    NVM -.->|Adopt as External Node Runtime| Reg
    ScoopUV -->|Redirect UV_CACHE_DIR| CacheCoord
    CacheCoord --> VaultUV
    Reg --> EnvRouter
    EnvRouter --> SharedPool
```

---

## 3. Prioritized Adoption Execution Phases

### Phase 1: uv Cache Centralization & C: Drive Protection
- **Target**: Scoop `uv` on Drive C: currently maintains an uncoordinated `archive-v0` cache at `C:\Users\hp\scoop\persist\uv\cache` consuming **5.11 GB**.
- **Adoption Action**:
  Configure user environment variable:
  `UV_CACHE_DIR = "E:\Workspace\Active\ULVO\vault\packages\python\uv-cache"`
- **Benefit**:
  - Immediately stops external uv runs from depositing multi-gigabyte archives onto C:.
  - Unifies all package downloads into ULVO's authoritative vault on Volume E:.
  - Unlocks NTFS hardlinking between CLI-spawned environments and ULVO-managed environments.
- **Risk**: None. Supported natively by `uv` configuration contract.

### Phase 2: Host Java Toolchain Adoption (Temurin JDK 21)
- **Target**: `C:\Program Files\Eclipse Adoptium\jdk-21.0.4.7-hotspot` (318.31 MB).
- **Adoption Action**:
  Register Temurin JDK 21 as `ManagedExternal` in `vault/registry/toolchains.json`.
- **Benefit**:
  - Provides ULVO projects with a verified Java 21 compiler and runtime.
  - Zero storage consumed on Drive E: (no duplicate copying).
  - Clean open-source compliance (GPLv2 + Classpath Exception).
- **Risk**: None. Retains existing `JAVA_HOME` configuration.

### Phase 3: MSYS2 Toolchain Unification & Ruby Deduplication
- **Target**: `C:\Ruby40-x64\msys64` (953 MB embedded MSYS2) and `C:\msys64` (5.22 GB).
- **Adoption Action**:
  Configure RubyInstaller via `ridk use --msys64 "C:\msys64"` (or target `vault\toolchains\msys2`).
- **Benefit**:
  - Unifies C/C++ compilation across Ruby, MSYS2, and ULVO.
  - Enables subsequent safe retirement of the 953 MB embedded Ruby MSYS2 copy.
- **Risk**: Medium. Requires verifying native gem compilation before retirement.

### Phase 4: Node.js & NVM Coordination
- **Target**: `C:\Program Files\nodejs` (NTFS symbolic link to `C:\Users\hp\AppData\Roaming\nvm\v24.15.0`).
- **Adoption Action**:
  Register Node 24.15.0 via `UniversalToolchainScanner` as `External` runtime.
- **Benefit**:
  - Allows ULVO projects to execute `node`, `npm`, and `pnpm` seamlessly.
  - Zero duplicate runtime storage on Drive E:.
- **Risk**: None. Node continues executing through existing NVM version manager.
