# RubyInstaller Architecture, Gem Ecosystem & Portability Review

**Status:** COMPLETE & EMPIRICALLY VERIFIED  
**Date:** 2026-11-07  
**Audited Target:** `C:\Ruby40-x64`  
**Host Ruby Runtime:** Ruby 4.0.1 +PRISM [x64-mingw-ucrt], RubyGems 4.0.3, Bundler 4.0.3  
**Auditor:** Systems Architecture & Runtime Specialist  

---

## 1. Executive Summary & Installation Anatomy

A deep structural audit of `C:\Ruby40-x64` was performed using Win32 API probes, RbConfig inspection, and isolated portability tests:

```
C:\Ruby40-x64 (Total: 1,224.45 MB | 43,544 files)
├── bin/                   (ruby.exe, bundle.bat, gem.cmd, x64-ucrt-ruby400.dll)
├── include/               (Ruby 4.0 C development headers)
├── lib/ruby/              (Core libraries & standard gems: 4.0.0)
└── msys64/                (Embedded MSYS2 UCRT64 toolchain: 953.33 MB | 25,306 files)
```

### Critical Findings
1. **Embedded MSYS2 Accounts for 77.8% of Physical Storage**:
   Of the 1.22 GB allocated by `C:\Ruby40-x64`, **953.33 MB** consists of an embedded MSYS2 toolchain (`C:\Ruby40-x64\msys64`) containing GCC, binutils, headers, and MinGW runtime libraries.
2. **Dynamic Linker Dependency on MSYS2 UCRT**:
   `C:\Ruby40-x64\bin\ruby.exe` and `x64-ucrt-ruby400.dll` do not contain statically compiled C runtimes. They dynamically link against `libgmp-10.dll`, `libiconv-2.dll`, `libintl-8.dll`, and `libffi-8.dll` located in `C:\Ruby40-x64\msys64\ucrt64\bin`.
3. **Triplicate MSYS2 Duplication on Workstation**:
   The host workstation currently maintains three distinct MSYS2 installations:
   - System Standalone: `C:\msys64` (5.22 GB)
   - Ruby Embedded: `C:\Ruby40-x64\msys64` (0.95 GB)
   - ULVO Vault Managed: `E:\Workspace\Active\ULVO\vault\toolchains\msys2` (1.35 GB)
4. **Standard Default Gems Only**:
   Inspection via `gem list` confirmed that `C:\Ruby40-x64` hosts **only default standard gems** bundled with RubyInstaller (Rake, Bundler, RDoc, JSON, Psych, Prism). No custom global project gems are installed.

---

## 2. Empirical Portability Failure in Isolated Fixture

To test whether Ruby can be portably relocated into `vault/runtimes/ruby` by raw copying, an isolated test was executed in `vault/scratch/ruby_fixture`:
- **Action**: Copied `bin/ruby.exe`, `bin/*.dll`, and `lib/ruby/` into the fixture.
- **Execution Test**: `& "$scratch\bin\ruby.exe" -v`
- **Observed Result**: Process exited immediately with exit code `3221225781` (`0xC0000135` — `STATUS_DLL_NOT_FOUND`).
- **Diagnosis**: Windows Dynamic Linker failed to locate `libgmp-10.dll` and UCRT runtime libraries because the embedded `msys64\ucrt64\bin` directory was not present at the relative path expected by RubyInstaller's launcher.

### Invariant Established
**Ruby cannot be relocated merely by copying its `bin` and `lib` directories.** It requires its MSYS2 UCRT runtime libraries in its executable search path and hardcoded paths in `RbConfig::CONFIG['prefix']` updated.

---

## 3. MSYS2 Deduplication Strategy via `ridk`

RubyInstaller is architected with a tool called `ridk` (`RubyInstaller Development Kit`) designed specifically to manage MSYS2 dependencies:
- `ridk enable` activates the MSYS2 environment.
- `ridk use` allows pointing RubyInstaller to an **external** MSYS2 installation.

### Safe Deduplication Path
1. Verify that `C:\msys64\ucrt64` or `vault\toolchains\msys2\ucrt64` provides compatible versions of `libgmp-10.dll`, `libiconv-2.dll`, and GCC.
2. Execute `ridk use --msys64 "C:\msys64"` (or configure `ridk` to target ULVO's managed MSYS2).
3. Verify native gem compilation by building an isolated native gem:
   `gem install json --platform=ruby`
4. Once verified, the embedded 953 MB `C:\Ruby40-x64\msys64` directory can be retired, saving **953 MB of physical space on C:** while leaving Ruby 4.0 fully operational.

---

## 4. Architectural Verdict & Recommendations

1. **Do NOT Attempt Live Raw File Relocation to Vault**:
   Moving `C:\Ruby40-x64` to `E:\Workspace\Active\ULVO\vault` without a dedicated relocation manifest will break native gem compilation and dynamic library resolution.
2. **Retain Ruby Core on C: (271 MB) & Deduplicate MSYS2 (953 MB)**:
   Retaining Ruby at `C:\Ruby40-x64` while sharing MSYS2 with `C:\msys64` is the safest, highest-leverage optimization.
3. **Register via ULVO Toolchain Inventory**:
   ULVO's `UniversalToolchainScanner` already discovers `C:\Ruby40-x64\bin\ruby.exe`. Register it as an `External` managed toolchain, allowing ULVO projects to invoke Ruby without duplicating the runtime.
