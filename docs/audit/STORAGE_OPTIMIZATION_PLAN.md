# ULVO Storage Optimization Plan (Evidence-Backed & Risk-Ranked)

**Document Classification:** Optimization & Reclamation Strategy  
**Audit Baseline:** November 7, 2026  
**Safety Gate:** STRICT READ-ONLY AUDIT ONLY. Zero deletion or mutation is authorized by this document. All proposed reclamation actions require separate explicit user confirmation.

---

## 1. Prioritized Optimization Opportunities

| Rank | Candidate Target | Category | Measurable Physical Recoverable Storage | Risk Tier | Complexity | Reversibility | Impact on Offline Operation | Action Classification |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **1** | Cargo `target/debug` and `target/x86_64-pc-windows-gnu` | Disposable Compiler Intermediates | **10.42 GB (11,184,841,088 B)** | **VERY LOW** | Trivial | 100% Reversible (`cargo build`) | None (Source code & lockfiles untouched) | **REQUIRES EXPLICIT RESOURCE APPROVAL** |
| **2** | Dead PyTorch Wheel Extractions in `archive-v0` (`torch 2.14.0+cu130`, `torch 2.14.0 cpu`, etc.) | Unreferenced Extracted Package Archives | **3.69 GB (3,970,716,663 B)** | **LOW** | Low | Reversible (`uv cache prune` / redownload if needed) | Minor (obsolete versions; 2.6.0+cu124 preserved) | **REQUIRES EXPLICIT RESOURCE APPROVAL** |
| **3** | Orphaned AstraRun & CrossModalLab Environments (`env_crossmodallab_a4872f01b9da`, 4 AstraRun envs) | Abandoned Materialized Virtualenvs | **0.85 GB (net physical)** / **7.43 GB (logical)** | **LOW** | Low | Reversible (Projects deleted or have active worktrees) | None (Projects do not exist on disk) | **REQUIRES EXPLICIT RESOURCE APPROVAL** |
| **4** | Scoop `uv` Cache on Drive C: (`C:\Users\hp\scoop\persist\uv\cache`) | External Package Cache Duplication | **5.01 GB (5,377,654,237 B)** | **MEDIUM** | Low | Reversible (rerun uv / configure `UV_CACHE_DIR`) | None if redirected to E: vault | **REQUIRES REVIEW** |
| **5** | Redundant Java 21 JDK Distributions on C: (RedHat OpenJDK 21 + JRE vs Adoptium Temurin 21) | Redundant System Runtimes | **0.42 GB (443,256,026 B)** | **MEDIUM** | Medium | Reversible (WinGet reinstall) | None (Adoptium Temurin 21 remains primary) | **REQUIRES REVIEW** |
| **6** | Python 3.10 and 3.11 System Installers on C: (`C:\Program Files\Python310`, `AppData\Local\Programs\Python311`) | External Python Toolchain Redundancy | **0.36 GB (381,321,542 B)** | **HIGH** | High | Reversible (WinGet reinstall) | May affect external scripts outside ULVO | **BLOCKED** |
| **7** | External MSYS2 on C: (`C:\msys64`: 5.10 GB vs `vault\toolchains\msys2`: 1.35 GB) | Cross-Volume Toolchain Duplication | **5.10 GB** | **HIGH** | High | Reversible (reinstall MSYS2) | External build scripts may depend on C:\msys64 | **BLOCKED** |
| **8** | Hugging Face Cache on C: (`C:\Users\hp\.cache\huggingface`: 3.48 GB GGUF models) | External Model Weight Cache | **3.48 GB** | **MEDIUM** | Low | Reversible (HF download) | GGUF models used by local LLM apps | **REQUIRES REVIEW** |

---

## 2. Total Recoverable Space Breakdown

### Immediate Safe Workstation Reclamation (Phase A - Low Risk)
- **Target Debug Objects:** 10.42 GB (freed on Drive E:)
- **Dead Wheel Archives (PyTorch 2.14.0/2.14.1 unreferenced):** 3.69 GB (freed on Drive E:)
- **5 Abandoned Virtualenvs (wrapper files):** 0.85 GB (freed on Drive E:)
- **Subtotal Phase A Physical Savings on Drive E::** **14.96 GB**
- **Impact on Drive E: Free Space:** Increases free space from **6.97 GB (3.13%)** to **21.93 GB (9.82%)**, safely clearing the critical storage crunch!

### Consolidated Workstation Optimization (Phase B - User-Approved Coordination)
- **Scoop uv cache consolidation to E: vault:** 5.01 GB (freed on Drive C:)
- **Redundant RedHat Java 21 retirement:** 0.42 GB (freed on Drive C:)
- **Hugging Face cache consolidation (`HF_HOME` to E:):** 3.48 GB (freed on Drive C:)
- **Subtotal Phase B Physical Savings on Drive C::** **8.91 GB**
- **Impact on Drive C: Free Space:** Increases free space from **23.16 GB** to **32.07 GB**.

---

## 3. Strict Safety & Protection Protocols

### Permanent Prohibition (Under No Circumstances Modify):
1. `E:\Workspace\Active\CrossModalLab` and its environment `env_crossmodallab_260321b07610`.
   - Python 3.11.16, PyTorch 2.6.0+cu124, CUDA bindings, and model checkpoints are permanently preserved.
2. `E:\cache\huggingface\models--HuggingFaceTB--SmolVLM2-2.2B-Instruct` (8.61 GiB) and `models--Qwen--Qwen3-VL-2B-Instruct` (3.97 GiB).
3. `E:\Docker\DockerDesktopWSL\disk\docker_data.vhdx` (18.56 GB) and `E:\WSL\ext4.vhdx` (12.37 GB).
4. `E:\Workspace\Active\ULVO\target\release\*.exe` (the release binaries).
5. All `.ulvo/manifest.toml` and `requirements.lock` files across all workspaces.

---

## 4. Execution Sequence When Authorized

```mermaid
flowchart TD
    A["Operator Authorizes Group B Reclamation"] --> B["Step 1: ulvo storage build-prune (Reclaims 10.42 GB on E:)"]
    B --> C["Step 2: Reclaim 5 Orphaned Environments (Reclaims 0.85 GB physical, 7.43 GB logical)"]
    C --> D["Step 3: uv cache prune --cache-dir vault/packages/python/uv-cache (Reclaims 3.69 GB dead wheels)"]
    D --> E["Step 4: Verify CrossModalLab Smoke Test (PyTorch 2.6.0+cu124, CUDA, RTX 2050)"]
    E --> F["Step 5: Measure Drive E: Free Space Delta (Target: +14.96 GB)"]
```
