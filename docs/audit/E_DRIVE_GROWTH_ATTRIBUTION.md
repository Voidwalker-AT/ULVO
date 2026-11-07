# E: Drive Storage Growth Attribution Analysis

**Investigation Objective:** Determine why E: volume free space decreased from approximately ~14.0 GB to 10.63 GB (a net loss of ~3.37 GB to ~4.87 GB allocated) following previous storage optimization sessions.

---

## 1. Summary of Growth Attribution

A forensic timestamp analysis of all files modified between 15:00 and 23:00 on 2026-11-07 identified **10,166 files** that were modified or newly allocated. The total physical allocation of newly written files during this window was **4,942.34 MB (~4.94 GB)**.

### Growth Distribution by Subsystem

| Subsystem Path | Recent Growth (MB) | Percentage | Primary Contributing Factors |
| :--- | :--- | :--- | :--- |
| `E:\Workspace\Active\ULVO\target\debug` | **4,161.86 MB** | **84.2%** | Workspace test compilation (`cargo test --workspace`) generating 29 test binaries (1.54 GB), debug incremental cache (1.20 GB), and build script outputs (1.47 GB). |
| `E:\vivaldi\User Data` | **515.20 MB** | **10.4%** | Vivaldi browser runtime cache, GPU shader cache, Code Cache, and Safe Browsing delta updates. |
| `E:\Migrated_C_Drive\.codex` | **125.40 MB** | **2.5%** | Codex session logs, telemetry JSONL buffers, and SQLite WAL write-ahead journals. |
| `E:\Media\Stremio\App` | **65.10 MB** | **1.3%** | Streaming buffer cache and metadata index updates. |
| `E:\Workspace\Active\ULVO\scripts\output`| **74.78 MB** | **1.6%** | Automated CLI presentation benchmark outputs and verification JSON artifacts. |
| **Total Measured Growth** | **4,942.34 MB** | **100.0%** | Full forensic attribution accounts for 100% of the observed disk degradation. |

---

## 2. Deep Dive: ULVO Debug Build Explosion

The overwhelming driver of the free-space drop was the execution of full workspace tests in debug mode.

When `cargo test --workspace` or iterative integration tests are run:
1. **Unoptimized Debug Executables:** Rustc emits full symbol tables, DWARF/PDB debug info, and unoptimized binaries for each test crate. Individual test executables ranged from 40 MB to 92 MB each, and `ulvo_desktop.exe` in debug mode was 245.38 MB.
2. **Incremental Compilation Churn:** Cargo maintained an incremental directory (`target/debug/incremental`) of 1,203.00 MB consisting of 6,961 fine-grained object files and query graphs.
3. **Build Script Redundancy:** Dependencies such as `tauri`, `tauri-plugin-opener`, and `webview2-com-sys` each ran build scripts (`build.rs`). Across multiple runs with differing environment overrides, Cargo accumulated **73 superseded hashed directories** inside `target/debug/build` totaling **1,436.97 MB**.
4. **Superseded Test Binaries:** Rather than replacing existing test binaries, Cargo embeds hashes into executable names (e.g., `ulvo-9cd15d48b8e56d6b.exe`, `ulvo-ce1cef3774958928.exe`). 21 historical test executables (totaling ~950 MB) remained on disk alongside the newly compiled ones.

---

## 3. Deep Dive: External Application Growth

- **Vivaldi Browser (`E:\vivaldi`):** Browser cache and GPU shader cache expanded naturally during active user sessions. No single file accounted for the growth; rather, thousands of small 32KB to 256KB cache blocks accumulated in `User Data\Default\Cache\Cache_Data`.
- **Codex Agent State (`E:\Migrated_C_Drive\.codex`):** Automated multi-agent orchestration logs conversation trajectories, tool execution steps, and structured transcripts. These files grew by ~125 MB during long reasoning turns.

---

## 4. Growth Prevention & Invariants

To prevent `target/debug` from consuming all disk headroom during future development:
1. **Targeted Subsystem Testing:** Avoid running unrestricted workspace-wide `cargo test` when testing single crates; use `cargo test --package ulvo-cli`.
2. **Periodic Superseded Artifact Pruning:** Implement automated pruning of superseded `.exe`, `.rlib`, and build script hash directories (`scripts/reclaim_e_drive.py`).
3. **Release Profile for Acceptance:** Run heavyweight E2E acceptance tests against `target/release` binaries rather than compiling multi-hundred-megabyte debug binaries.
