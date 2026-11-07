# UV Cache Reference Architecture & Hardlink Graph Audit

**Subsystem:** ULVO Python Package Vault & UV Cache  
**Primary Cache Path:** `E:\Workspace\Active\ULVO\vault\packages\python\archive-v0`  
**Shared Pool Path:** `E:\Workspace\Active\ULVO\vault\packages\python\shared`  
**Managed Environments:** `E:\Workspace\Active\ULVO\vault\environments\python`  

---

## 1. Reference Architecture & Inode Linking Model

ULVO operates a tiered storage model for Python dependencies designed to minimize physical disk consumption while providing isolated Python virtual environments:

```
+-------------------------------------------------------------+
|     UV Central Cache: vault/packages/python/archive-v0       |
|     131,778 files | 16.59 GB Physical                       |
+-------------------------------------------------------------+
               |                               |
       Hardlinks (st_nlink > 1)        Hardlinks (st_nlink > 1)
               v                               v
+-------------------------------+   +-------------------------------+
|  Shared Packages Pool         |   |  Managed Virtual Environments |
|  vault/packages/python/shared |   |  env_crossmodallab_*          |
|  16,056 files (4.51 GB log.)  |   |  env_astrarun_*               |
|  0.13 GB Unique Physical      |   |  181,457 files (41.36 GB log.)|
|  (97.1% Deduplication)        |   |  4.93 GB Unique Physical      |
+-------------------------------+   +-------------------------------+
```

---

## 2. Inode Linking Audit Statistics

A full forensic traversal of 329,291 files across the Python subsystem yielded the following reference statistics:

| Storage Location | Apparent Logical Size | Unique Physical Size | Total Files | Hardlinked Files (`st_nlink > 1`) | Single-Link Files (`st_nlink == 1`) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `archive-v0` (UV Cache) | 16.28 GB | **16.59 GB** | 131,778 | 80,583 | 51,195 |
| `shared` (Package Pool) | 4.51 GB | **0.13 GB** | 16,056 | 15,604 | 452 |
| `environments/python/*` | 41.36 GB | **4.93 GB** | 181,457 | 159,956 | 21,501 |
| **Combined Subsystem** | **62.15 GB** | **21.65 GB** | **329,291** | **256,143** | **73,148** |

### Key Architectural Findings:
1. **40.50 GB Hardlink Savings:** In the Python subsystem alone, hardlinking prevents **40.50 GB** of redundant physical writes.
2. **51,195 Unreferenced Cache Blobs:** In `archive-v0`, 51,195 files (consisting of raw wheels, unreferenced intermediate tarballs, and superseded package versions) have `st_nlink == 1`. These represent future candidates for selective cache reclamation once retention policies are applied.
3. **Protected Inodes in `CrossModalLab`:** The active research environment `env_crossmodallab_260321b07610` relies on 18,291 hardlinked files (including PyTorch 2.6.0+cu124 CUDA libraries `torch_cuda.dll`, `c10.dll`). **None of these inodes were mutated, disconnected, or damaged during the reclamation process.**
