# ULVO Resource Migration & Retirement Plan

**Document Purpose:** Bounded, granular inventory of candidate migrations and retirements across workstation storage.  
**Authorization Notice:** PROPOSALS ONLY. No deletion, relocation, or uninstallation is executed during this mission. Execution requires explicit operator command.

---

## 1. Candidate Retirement Inventory (Low Risk / Fully Verified)

### Candidate 1: Cargo Debug Build Intermediates
- **Exact Path:** `E:\Workspace\Active\ULVO\target\debug` and `E:\Workspace\Active\ULVO\target\x86_64-pc-windows-gnu\debug`
- **Current Allocation:** **10,665.53 MB (10.42 GB)** | 26,865 files
- **Owner:** Cargo / rustc
- **Why it Exists:** Accumulated unoptimized compiler object files (`.rlib`, `.pdb`, `deps/`, `build/`) from local debug builds and test iterations.
- **Why it can be Retired:** ULVO's authoritative binaries are built in release mode (`bin/ulvo.exe` and `target/release/ulvo.exe`). Debug intermediates are 100% regenerable on demand via `cargo build`.
- **Proposed Command:** `ulvo storage build-prune` (or manual targeted removal of `target/debug` and `target/x86_64-pc-windows-gnu/debug`).
- **Safety Gate:** Verify release binaries in `bin/` and `target/release/` remain untouched.

### Candidate 2: Dead PyTorch Wheel Extractions in Vault `archive-v0`
- **Exact Paths:**
  - `E:\Workspace\Active\ULVO\vault\packages\python\uv-cache\archive-v0\fwRfVIXfhcg95Ysz` (`torch-2.14.0+cu130.dist-info`: 2,878.88 MB / 2.81 GB)
  - `E:\Workspace\Active\ULVO\vault\packages\python\uv-cache\archive-v0\QLaYNrxIP29bBhVJ` (`torch-2.14.0.dist-info` CPU: 453.84 MB / 0.44 GB)
  - `E:\Workspace\Active\ULVO\vault\packages\python\uv-cache\archive-v0\C4D3-kl2HxDZ2zDc` (`torchvision-0.20.1+cu121`: 178.50 MB)
  - `E:\Workspace\Active\ULVO\vault\packages\python\uv-cache\archive-v0\EVa8tbJQ8Wzv_E7n` (`torchvision-0.29.0+cu130`: 176.22 MB)
- **Current Allocation:** **3,687.44 MB (3.60 GB)**
- **Owner:** ULVO `uv` package manager cache
- **Why it Exists:** Leftover wheel extractions from obsolete PyTorch versions tested in earlier stages.
- **Why it can be Retired:** Zero active environments reference these wheels. Verified link count `nlink == 1`.
- **Proposed Command:** `ulvo cache prune` (which executes `uv cache prune --cache-dir vault/packages/python/uv-cache`).
- **Safety Gate:** Verify PyTorch `2.6.0+cu124` (`keK1tV7cMl7DEYpc`) and `2.5.1+cu121` (`eXqitRanhTUGTEwl`) remain preserved.

### Candidate 3: Abandoned Vault Virtual Environments
- **Exact Paths:**
  - `E:\Workspace\Active\ULVO\vault\environments\python\env_crossmodallab_a4872f01b9da` (4,731.0 MB logical | 18,723 files, orphaned from 10/20)
  - `E:\Workspace\Active\ULVO\vault\environments\python\env_astrarun_anti_1814ec4bfeff` (729.0 MB logical | 6,339 files)
  - `E:\Workspace\Active\ULVO\vault\environments\python\env_astrarun_anti_5e13532fa951` (683.4 MB logical | 5,001 files)
  - `E:\Workspace\Active\ULVO\vault\environments\python\env_astrarun_anti_c07fadbcb0d1` (686.5 MB logical | 5,253 files)
  - `E:\Workspace\Active\ULVO\vault\environments\python\env_astrarun_anti_e65c81f8b247` (714.7 MB logical | 6,209 files)
- **Current Allocation:** **7,544.6 MB (7.37 GB logical | ~0.85 GB net unique physical)**
- **Owner:** ULVO Vault Orchestrator
- **Why it Exists:** Owner projects were deleted (`E:\Workspace\Agents\AstraRun-Anti` does not exist on disk) or lack ownership files.
- **Why it can be Retired:** Safe to reclaim because target projects do not exist. Quiescent (0 leased processes, 0 active PIDs).
- **Proposed Action:** Reclaim via `ulvo env reclaim` or targeted directory removal of these 5 specific directories.

---

## 2. Candidate Migration Inventory (Medium Risk / System Coordination Required)

### Candidate 4: Scoop `uv` Cache Consolidation
- **Exact Path:** `C:\Users\hp\scoop\persist\uv\cache`
- **Current Allocation:** **5,128.53 MB (5.01 GB)** | 38,337 files
- **Owner:** Scoop package manager (`uv` app)
- **Why it Exists:** Standalone `uv` CLI managed by Scoop maintains its own separate cache on drive C:.
- **Consolidation Proposal:** Set user environment variable `UV_CACHE_DIR=E:\Workspace\Active\ULVO\vault\packages\python\uv-cache`. Once tested, retire `C:\Users\hp\scoop\persist\uv\cache`.
- **Expected Recovery on C::** **5.01 GB**.

### Candidate 5: Redundant Red Hat OpenJDK 21 Distributions
- **Exact Paths:**
  - `C:\Program Files\RedHat\java-21-openjdk-21.0.4.0.7-1` (332.20 MB)
  - `C:\Program Files\RedHat\java-21-openjdk-21.0.4.0.7-1.jre` (90.52 MB)
- **Current Allocation:** **422.72 MB** | 888 files
- **Owner:** Red Hat MSI / WinGet
- **Why it Exists:** Coexists alongside Eclipse Adoptium Temurin JDK 21 (`C:\Program Files\Eclipse Adoptium\jdk-21.0.4.7-hotspot`: 326.19 MB).
- **Consolidation Proposal:** Verify whether Red Hat OpenJDK is specifically required by any local enterprise tool. If not, retire via `winget uninstall RedHat.OpenJDK.21`.
- **Expected Recovery on C::** **0.42 GB**.

### Candidate 6: Hugging Face Model Cache Consolidation
- **Exact Paths:**
  - `C:\Users\hp\.cache\huggingface` (3,484.77 MB / 3.40 GB on C:)
  - `E:\cache\huggingface` (12,889.73 MB / 12.59 GB on E:)
- **Why it Exists:** Default HF cache on C: stores GGUF models (`Qwen2.5-Coder-1.5B`: 2.29 GB, `Spark-X2.5-1.7B`: 1.06 GB), while E: stores multimodal vision models (`SmolVLM2-2.2B`: 8.61 GiB, `Qwen3-VL-2B`: 3.97 GiB).
- **Consolidation Proposal:** Unify under `HF_HOME=E:\cache\huggingface`. Move or redownload GGUF models to E: to free space on C:.
- **Expected Recovery on C::** **3.40 GB**.

---

## 3. Blocked / Protected Resources (Permanently Excluded from Retirement)

| Resource | Path | Size | Reason for Permanent Protection |
| :--- | :--- | :--- | :--- |
| **CrossModalLab Managed Env** | `vault\environments\python\env_crossmodallab_260321b07610` | 4.74 GB | Active protected production research project with PyTorch 2.6.0+cu124 and RTX 2050 CUDA bindings. |
| **SmolVLM2 & Qwen3 Weights** | `E:\cache\huggingface` | 12.59 GB | Active research model checkpoints required for CrossModalLab execution. |
| **Docker WSL2 VHDX** | `E:\Docker\DockerDesktopWSL\disk\docker_data.vhdx` | 18.56 GB | Active Docker containers, databases, and microservices virtual disk. |
| **WSL2 Ubuntu Root VHDX** | `E:\WSL\ext4.vhdx` | 12.37 GB | Main workstation Linux environment root filesystem. |
| **System Python 3.13** | `C:\Users\hp\AppData\Local\Programs\Python\Python313` | 1.07 GB | Primary Windows launcher default Python runtime used by host scripts. |
| **Node.js Runtime** | `C:\Program Files\nodejs` | 3.31 GB | Primary host Node runtime and global CLI tools (`@mimo-ai`, `typescript`, `corepack`). |
| **System MSYS2** | `C:\msys64` | 5.10 GB | Host native MinGW/GCC toolchain referenced by Windows developer tooling. |
| **Active AstraRun Worktree** | `vault\environments\python\env_astrarun_anti_936a2ab0d948` | 1.78 GB | Active development environment for AstraRun-Anti worktree. |
