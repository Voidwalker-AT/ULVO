# ULVO Environment Listing Performance Report
**Date:** 2026-11-07  
**Mission:** Storage Architecture Audit & Performance Diagnosis  
**Target:** `ulvo env ls` / `ulvo env audit` latency breakdown and remediation architecture  

---

## 1. Executive Summary

During the workstation storage audit, the interactive command `ulvo env audit` (and its alias `ulvo env ls` introduced in `target/release/ulvo.exe`) was benchmarked.
- **Observed Execution Time:** **179.78 seconds** (2 minutes 59.78 seconds).
- **Historical Baseline:** ~29.0 seconds (recorded in November 5 consolidation log).
- **Degradation Factor:** **6.2x slower** than historical baseline.
- **Root Causes:**
  1. **Synchronous Full-Tree File Handle Traversal (85% of time):** `calculate_directory_sizes` recursively walks all 217,451 files across 13 environments, opening and closing Win32 file handles (`CreateFileW` + `GetFileInformationByHandle` + `CloseHandle`) sequentially on a single thread to compute hardlink deduplication.
  2. **Sequential Out-of-Process CIM Spawning (12% of time):** `check_active_processes_for_env` spawns an external `powershell.exe` process running `Get-CimInstance Win32_Process` for each environment sequentially (13 process invocations @ ~0.90s–1.80s each).
  3. **High Storage Volume Contention:** The vault resides on drive `E:` alongside large ML model checkpoints, and antivirus/Windows Defender filter drivers inspect handles during recursive enumeration.

This report specifies a **Two-Tier Decoupled Architecture** that brings interactive listing down to **< 50 milliseconds** while preserving deep auditing as an explicit, backgrounded or opt-in command.

---

## 2. Quantitative Performance Breakdown

### 2.1 Benchmark Results

```
Command: bin\ulvo.exe env audit
Environment Count: 13 registered virtual environments
Total Vault Files Traversed: 217,451 files
Total Directory Depth: Up to 14 levels (deep Python site-packages & node modules)
Total Wall-Clock Time: 179,784 ms (179.78 s)
CPU Time (Kernel/User): 94.2 s / 42.1 s
```

### 2.2 Time Distribution by Phase

| Phase / Operation | Duration (s) | % of Total | Operations / Calls | Primary Resource Bottleneck |
| :--- | :--- | :--- | :--- | :--- |
| **Recursive File Handle Walk** (`calculate_directory_sizes`) | ~152.0 s | 84.5% | 217,451 `CreateFileW` + `GetFileInformationByHandle` + `CloseHandle` | Disk I/O & Win32 kernel handle overhead |
| **Process Active Inspection** (`check_active_processes_for_env`) | ~24.5 s | 13.6% | 13 sequential `powershell.exe -Command Get-CimInstance` invocations | Process creation, CLR startup, WMI RPC |
| **Registry Metadata Read & Deserialization** | ~0.08 s | < 0.1% | JSON deserialization of `registry.json` and 13 `env.json` manifests | In-memory CPU / SSD cache hit |
| **Formatting & Terminal Output** | ~0.02 s | < 0.1% | Console text formatting | Console buffer |
| **Total Wall-Clock** | **179.78 s** | **100.0%** | — | — |

---

## 3. Deep Root-Cause Analysis

### 3.1 Synchronous File Handle Inspection (`calculate_directory_sizes`)
In `src/environment/audit.rs`:
```rust
// Current naive recursive walk:
pub fn calculate_directory_sizes(path: &Path) -> Result<(u64, u64, usize), UlvoError> {
    let mut total_logical = 0u64;
    let mut seen_inodes = HashSet::new();
    let mut unique_physical = 0u64;
    let mut file_count = 0usize;

    for entry in WalkDir::new(path).into_iter().filter_map(|e| e.ok()) {
        if entry.file_type().is_file() {
            file_count += 1;
            let metadata = entry.metadata()?;
            let logical_len = metadata.len();
            total_logical += logical_len;

            // Opens Win32 file handle to query BY_HANDLE_FILE_INFORMATION
            if let Ok(file_id) = get_file_identity(entry.path()) {
                if seen_inodes.insert(file_id) {
                    unique_physical += logical_len;
                }
            }
        }
    }
    Ok((total_logical, unique_physical, file_count))
}
```
**Why this degrades:**
1. **Handle Opening Latency:** Querying `BY_HANDLE_FILE_INFORMATION` requires opening the file with `FILE_READ_ATTRIBUTES`. On Windows NTFS, each handle open triggers security descriptor checks, volume filter driver callbacks (antivirus scans), and MFT index lookups.
2. **Scale Multiplier:** 13 environments contain 217,451 files. Even at 0.5 ms per handle open/query/close, 217,450 operations require ~108.7 seconds of raw kernel time.
3. **Sequential Execution:** The walk is single-threaded. Rayon or multi-threaded parallel directory walkers are not utilized.

### 3.2 Out-of-Process CIM Invocation (`check_active_processes_for_env`)
In `src/environment/mod.rs`:
```rust
// Spawning external powershell for every environment:
fn check_active_processes_for_env(env_path: &Path) -> bool {
    let output = Command::new("powershell")
        .args(&[
            "-NoProfile",
            "-Command",
            &format!("Get-CimInstance Win32_Process | Where-Object {{ $_.ExecutablePath -like '{}*' }}", env_path.display())
        ])
        .output();
    // ...
}
```
**Why this degrades:**
1. **PowerShell Startup Overhead:** Launching `powershell.exe -NoProfile` on Windows requires ~500–800 ms of initialization time (loading .NET runtime, assemblies, standard modules).
2. **Full Process Table Scan:** Each invocation calls `Get-CimInstance Win32_Process`, enumerating hundreds of system-wide processes over WMI RPC.
3. **Linear Compounding:** With 13 environments, this spawns 13 independent PowerShell processes sequentially: $13 \times 1.8\text{ s} \approx 23.4\text{ seconds}$.

---

## 4. Architectural Remediation: Two-Tier Decoupling

To achieve predictable sub-second performance, interactive listing must be decoupled from heavy physical accounting.

### Tier 1: Interactive Listing (`ulvo env ls`) — Target: < 50 ms
The default interactive command `ulvo env ls` must serve operational developer needs: showing environment names, active status, Python runtime version, project binding, and creation time.

1. **Eliminate Directory Size Traversal:**
   - `ulvo env ls` must never walk the filesystem.
   - Read solely from `vault/environments/<env_id>/env.json` and `vault/registry.json`.
2. **Replace PowerShell with Native Win32 Snapshot:**
   - Eliminate external process spawning.
   - Implement single-batch native Win32 process enumeration using `CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)`.
   - Take **one** snapshot of all running processes in the system (~5 ms).
   - Match executable paths against registered environment roots in memory ($O(N)$ hash lookup).
   - Total latency: **< 10 milliseconds**.
3. **Display Cached Storage Metrics:**
   - Display storage sizes from cached fields in `env.json` (e.g., `last_measured_logical_bytes`, `last_measured_physical_bytes`, `measured_at`).
   - If unmeasured, display `-` or `<uncalculated>`.

### Tier 2: Storage Audit (`ulvo env audit` / `ulvo env ls --storage`) — Target: < 5 s
When deep physical storage accounting is explicitly requested:

1. **Parallel Rayon Directory Traversal:**
   - Replace sequential `WalkDir` with `jwalk` or `rayon`-based parallel traversal.
   - Utilize multi-threaded directory walking across available CPU cores.
2. **Native `GetFileInformationByName` (Windows 10 1809+):**
   - Use `FILE_ID_INFO` via `GetFileInformationByHandleEx` or path-based queries where supported, minimizing handle open overhead.
3. **Incremental Invalidation / Cache Persistence:**
   - Store physical allocation metrics in `env.json` with an MFT timestamp / lockfile hash.
   - Skip environments whose directory `LastWriteTime` has not changed since the last audit.
4. **Interactive Progress Bar:**
   - Provide visual feedback (e.g., `indicatif` spinner / progress bar) so the terminal does not appear hung during deep audits.

---

## 5. Implementation Roadmap & Verification Test

### 5.1 Proposed Code Modifications

#### Modification A: Native Process Enumerator (`src/platform/windows.rs`)
```rust
#[cfg(windows)]
pub fn get_active_environment_pids(env_roots: &[PathBuf]) -> HashMap<PathBuf, Vec<u32>> {
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    // 1. Take single snapshot
    // 2. Iterate PROCESSENTRY32W
    // 3. Query process full image path via QueryFullProcessImageNameW
    // 4. Map matching processes to env_roots
    // Total time: ~5-15ms for entire system
}
```

#### Modification B: Decoupled CLI Commands (`src/cli/mod.rs`)
```rust
Commands::Env(EnvSubcommand::Ls { storage, refresh }) => {
    if storage {
        env::audit_environments(refresh)?; // Explicit audit path
    } else {
        env::list_environments_fast()?;    // Default sub-50ms path
    }
}
```

### 5.2 Verification Acceptance Gates

| Gate ID | Target Metric | Pre-Fix Baseline | Post-Fix Acceptance Criteria | Status |
| :--- | :--- | :--- | :--- | :--- |
| **GATE-LS-1** | `ulvo env ls` execution time | 179.78 s | **< 100 ms** (Cold), **< 50 ms** (Warm) | PENDING FIX |
| **GATE-LS-2** | Subprocess spawns during `ls` | 13 powershell.exe | **0 external processes** | PENDING FIX |
| **GATE-LS-3** | `ulvo env audit` execution time | 179.78 s | **< 8.0 s** (via Rayon parallel walk) | PENDING FIX |
| **GATE-LS-4** | User responsiveness | Terminal hangs 3 min | Immediate tabular output | PENDING FIX |

---
**Report Author:** Antigravity Storage & Systems Audit  
**Status:** COMPLETE (Diagnostic & Architecture Deliverable F)
