# ULVO — E: Drive Physical Storage Recovery Results

**Execution Date:** 2026-11-07  
**Host Platform:** Windows 10.0.26300 (x86_64)  
**Target Drive:** Volume E: (`E:\Workspace\Active\ULVO`)  
**Reclamation Method:** Exact-file supersession analysis, link count verification, and surgical build-artifact unlinking.

---

## 1. Storage Metric Telemetry

| Measurement Stage | E: Free Bytes | E: Free GiB | E: Free GB | Status |
| :--- | :--- | :--- | :--- | :--- |
| **Pre-Flight Baseline** | `13,122,375,680` | 12.221 GiB | 13.122 GB | Baseline captured |
| **Pre-Pruning (Post Diagnostic Toolchain Run)** | `12,996,759,552` | 12.104 GiB | 12.997 GB | Diagnostic build delta (-125.62 MB) |
| **Post Priority F Pruning (46 superseded build artifacts)** | `14,018,842,624` | 13.056 GiB | 14.019 GB | +1,022,083,072 bytes (+1.022 GB) |
| **Net Recovery from Initial Baseline** | **+896,466,944 bytes** | **+0.835 GiB** | **+896.47 MB** | **VERIFIED PASS** |
| **Gross Pruned Physical Bytes** | **1,022,096,130 bytes** | **0.952 GiB** | **974.75 MB** | **VERIFIED PASS** |

---

## 2. Superseded Build Artifact Analysis

Before executing any deletion, an automated analysis scanned `target\debug\deps` to identify test executables and debug symbol files:
- **Total Executables in `target\debug\deps`:** 37 files (1,607.06 MB).
- **Current Active Test Binaries:** 14 files (632.33 MB) — newest timestamp per test crate.
- **Superseded Historical Test Binaries:** 23 files (974.73 MB).
- **Associated Debug Files (`.pdb`, `.d`):** 23 files (0.02 MB).
- **Link Count Invariant Check:** Every single superseded artifact was verified via Win32 `GetFileInformationByHandle`:
  - `nNumberOfLinks == 1` for all 46 candidate files (zero hardlink sharing).
- **Process Lock Check:** Verified 0 active cargo, rustc, or test runner processes locking the target files.

### Pruned Superseded Target List

| Target Filename | Size (MB) | Timestamp | Hardlink Count | Status |
| :--- | :--- | :--- | :--- | :--- |
| `agent_transport-d3561508ecccb203.exe` | 48.80 MB | 2026-11-07 13:46 | 1 | Unlinked |
| `agent_transport-e16949678e484407.exe` | 48.34 MB | 2026-11-07 13:38 | 1 | Unlinked |
| `cache_cli_acceptance-84ec5913b41acac0.exe` | 9.73 MB | 2026-11-07 13:16 | 1 | Unlinked |
| `cache_governance_tests-51ffc74c0a64c366.exe` | 49.88 MB | 2026-11-07 14:02 | 1 | Unlinked |
| `cas_adversarial-ad869f27f512ec98.exe` | 33.04 MB | 2026-11-07 13:42 | 1 | Unlinked |
| `cas_adversarial-12c792676a537f82.exe` | 32.94 MB | 2026-11-07 13:34 | 1 | Unlinked |
| `lease_telemetry-7b2fd5ee0083b7e2.exe` | 41.89 MB | 2026-11-07 13:45 | 1 | Unlinked |
| `lease_telemetry-6f34252684f718f1.exe` | 41.35 MB | 2026-11-07 13:35 | 1 | Unlinked |
| `project_registry_durability-f853217c5c7b6358.exe` | 42.81 MB | 2026-11-07 13:46 | 1 | Unlinked |
| `project_registry_durability-a1416bb338ffd0e1.exe` | 42.25 MB | 2026-11-07 13:36 | 1 | Unlinked |
| `ulvo-9cd15d48b8e56d6b.exe` | 64.02 MB | 2026-11-07 13:40 | 1 | Unlinked |
| `ulvo-064c56746e9b4d0b.exe` | 64.28 MB | 2026-11-07 13:37 | 1 | Unlinked |
| `ulvo-25e9b310692b26e5.exe` | 61.70 MB | 2026-11-07 13:30 | 1 | Unlinked |
| `ulvo-c7961a87ac3f1ed1.exe` | 61.37 MB | 2026-11-07 13:28 | 1 | Unlinked |
| `ulvo-b140a6945d24048a.exe` | 60.21 MB | 2026-11-07 13:19 | 1 | Unlinked |
| `ulvo_adapters-4563eecc3cdf0b3e.exe` | 33.44 MB | 2026-11-07 13:44 | 1 | Unlinked |
| `ulvo_adapters-c04f2e9a853089c9.exe` | 30.90 MB | 2026-11-07 13:33 | 1 | Unlinked |
| `ulvo_agent-49103b5becc63615.exe` | 7.55 MB | 2026-11-07 13:41 | 1 | Unlinked |
| `ulvo_core-842be615468357db.exe` | 23.73 MB | 2026-11-07 13:43 | 1 | Unlinked |
| `ulvo_discovery-8bd7cdd633c33d86.exe` | 40.31 MB | 2026-11-07 13:44 | 1 | Unlinked |
| `ulvo_discovery-2fe5c288b21ddc59.exe` | 39.77 MB | 2026-11-07 13:34 | 1 | Unlinked |
| `ulvo_services-0d81c2c388ddfbb9.exe` | 48.55 MB | 2026-11-07 13:45 | 1 | Unlinked |
| `ulvo_services-2229797559806c46.exe` | 47.88 MB | 2026-11-07 13:35 | 1 | Unlinked |
| *23 associated .pdb and .d files* | 0.02 MB | — | 1 | Unlinked |
| **Total Pruned Artifacts** | **974.75 MB** | — | **1** | **46 files removed** |

---

## 3. Post-Pruning Workspace Build Verification

Immediately after unlinking the 46 superseded build artifacts, the workspace was validated using the vault-managed Cargo toolchain:
```powershell
$env:RUSTUP_HOME = "E:\Workspace\Active\ULVO\vault\runtimes\rust\rustup"
$env:CARGO_HOME = "E:\Workspace\Active\ULVO\vault\runtimes\rust\cargo"
$env:PATH = "E:\Workspace\Active\ULVO\vault\runtimes\rust\cargo\bin;" + $env:PATH
cargo check --workspace
```
**Observed Result:**
```text
Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.48s
Exit code: 0 (Zero errors, zero warnings introduced)
```
Workspace build incremental caches remain 100% valid and operational.
