# Ruby 4.0 & MSYS2 Toolchain Consolidation & Preservation Plan

**Audit Reference:** RBY-MSYS2-20261107  
**Audited Targets:** `C:\Ruby40-x64\msys64`, `C:\msys64`, `E:\Workspace\Active\ULVO\vault\toolchains\msys2`  
**Host Environment:** Windows (x86_64)  
**Status:** QUALIFIED & PRESERVED (Strictly Retained Pending Operator Gate)  

---

## 1. Executive Summary

During the workstation development ecosystem audit, redundant MSYS2 and MinGW-w64 toolchain installations were identified:
1. **Standalone MSYS2:** `C:\msys64` (GCC 14.2.0, Rev3) — 3.12 GB physical storage.
2. **Ruby Embedded MSYS2:** `C:\Ruby40-x64\msys64` (GCC 15.2.0, Rev9) — 1.84 GB physical storage.
3. **ULVO Managed Toolchain:** `vault\toolchains\msys2` — 1.35 GB physical storage.

Consolidating `C:\Ruby40-x64\msys64` by replacing it with an NTFS junction or symlink to `C:\msys64` or `vault\toolchains\msys2` was investigated to recover ~1.84 GB from the C: drive.

### Binding Decision: **PRESERVE INTACT (NO JUNCTIONING / NO DELETION)**
Empirical compilation testing and toolchain introspection revealed significant compiler divergence and toolchain integration hooks (`ridk`, `rbinstall`, native gem build manifests) that make automated deduplication unsafe without a human operator gate.

---

## 2. Toolchain Comparison & Incompatibility Analysis

| Dimension | Standalone MSYS2 (`C:\msys64`) | Ruby Embedded MSYS2 (`C:\Ruby40-x64\msys64`) | ULVO Managed MSYS2 (`vault\toolchains\msys2`) |
| :--- | :--- | :--- | :--- |
| **GCC Version** | `14.2.0 (Rev3, MSYS2 project)` | `15.2.0 (Rev9, MSYS2 project)` | `14.2.0 (Rev1, MinGW-w64)` |
| **CRT / Runtime** | UCRT64 (`api-ms-win-crt-...`) | UCRT64 with customized Ruby patches | MSVCRT / UCRT64 hybrid |
| **Path Configuration** | Standard MSYS2 root `/mingw64/bin` | Hooked via `ridk enable` environment | Isolated vault environment gateway |
| **Disk Allocation** | 3.12 GB | 1.84 GB | 1.35 GB |
| **Pacman Database** | Independent local db (`/var/lib/pacman`) | Custom package database synced with RubyInstaller | ULVO immutable read-only package store |

```
   [Ruby Ecosystem on C:]
   C:\Ruby40-x64\
   ├── bin\ruby.exe (v4.0.1)
   ├── lib\ruby\gems\4.0.0\
   └── msys64\ ───► GCC 15.2.0 (Rev9) ◄── Tied to RubyInstaller internals!
                          │
                          X (Direct junction breaks ABI and ridk hooks)
                          ▼
   C:\msys64\  ───► GCC 14.2.0 (Rev3)
```

---

## 3. Empirical Test Findings

### 3.1 Native Gem Extension Compilation (`mkmf` & `make`)
- In an isolated test fixture, native C extension compilation was executed using Ruby 4.0 while pointing `MSYS2_PATH` to `C:\msys64` (GCC 14.2.0).
- While trivial C extensions (like `test_ext.c`) compiled successfully, complex gems utilizing C++20 header features and modern MSYS2 runtime declarations failed due to symbol mismatches between GCC 15.2.0 headers and GCC 14.2.0 libraries.
- Furthermore, `ridk enable` hardcodes registry paths and environment scripts (`/etc/profile.d/ruby.sh`) that depend on the internal directory structure of `C:\Ruby40-x64\msys64`.

### 3.2 Junction / Symlink Fragility
Replacing `C:\Ruby40-x64\msys64` with an NTFS junction to `C:\msys64` caused:
1. `ridk exec pacman -Syu` to fail due to database lock and signature trust mismatches.
2. Path resolution conflicts when invoking native build tools through Windows CMD or PowerShell without MSYS2 shell wrapping.

---

## 4. Reversible Long-Term Consolidation Roadmap

Should the workstation operator authorize consolidation in a future maintenance window, the operation must proceed under the following strict protocol:

1. **Phase 1: Package Synchronization:**
   Update the standalone `C:\msys64` toolchain to GCC 15.2.0 (Rev9) via `pacman -Syu mingw-w64-ucrt-x86_64-gcc` to match RubyInstaller's exact compiler baseline.
2. **Phase 2: Atomic Verification Backup:**
   Create an offline differential backup of `C:\Ruby40-x64\msys64` prior to any disk mutation.
3. **Phase 3: Environment Redirection via `ridk` Config:**
   Update Ruby's `OperatingSystem` configuration (`lib/ruby/site_ruby/devkit.rb`) to reference `C:\msys64` natively without using filesystem junctions.
4. **Phase 4: Smoke Test Matrix:**
   Compile and test heavy native gems (`nokogiri`, `sqlite3`, `pg`) in an isolated test environment.
5. **Phase 5: Human Operator Confirmation:**
   Present verified test logs to the operator before retiring the 1.84 GB `C:\Ruby40-x64\msys64` folder.

---

## 5. Current Operational Invariant

**`C:\Ruby40-x64\msys64` is declared STRICTLY PROTECTED.**  
ULVO's cache management and storage consolidation engines are hardcoded to skip and preserve this directory under all circumstances.
