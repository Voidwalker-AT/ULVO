# Remaining Storage Candidates & Operator Approval Catalog

**Classification:** High-Yield / Operator Confirmation Required  
**Target Volume:** `E:\`  

The items documented in this catalog represent substantial physical storage reclamation opportunities that lie outside ULVO's autonomous authority or affect external applications, user configurations, or developer toolchains. They are presented here for explicit operator review and confirmation.

---

## 1. Candidate Opportunity Matrix

| Candidate Path / Subsystem | Current Size | Estimated Reclaimable | Risk Level | Operational Mechanism | Description & Trade-offs |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **`E:\Migrated_C_Drive\.vscode\extensions`** | 4.91 GB | **2.20 GB - 2.80 GB** | **Low** | NTFS Transparent Compression (`compact /c /s`) | Compresses hundreds of TypeScript/JavaScript/JSON text files in VS Code extensions. 100% transparent; does not alter functionality or delete files. |
| **`E:\Docker` (WSL2 VHDX)** | 18.66 GB | **6.00 GB - 10.00 GB** | **Medium** | `docker system prune -a --volumes` followed by VHDX compact | Removes stopped containers, dead builder cache layers, and unused images. Shrinks virtual disk image on host volume. |
| **`E:\WSL` (`ext4.vhdx`)** | 12.37 GB | **3.00 GB - 5.00 GB** | **Medium** | `wsl --shutdown` + `diskpart` / `Optimize-VHD` | Reclaims unallocated physical blocks inside the virtual hard disk that were released by Ubuntu but retained by NTFS. |
| **`E:\cache\huggingface`** | 12.59 GB | **4.00 GB - 8.00 GB** | **Medium** | `huggingface-cli delete-cache` | Prunes superseded model weights or snapshot revisions for models no longer actively evaluated. |
| **`vault/packages/python/archive-v0`** | 16.59 GB | **4.00 GB - 6.00 GB** | **Low (with guardrails)** | `ulvo cache clean --dry-run` then `--apply` | Prunes 51,195 unreferenced wheels and packages (`st_nlink == 1`) that are not attached to any registered ULVO environment. |
| **`E:\vivaldi\User Data\Default\Cache`** | 0.85 GB | **0.70 GB** | **Low** | Browser internal cache clearance | Clears temporary web page resources and cached images. Regenerates dynamically during browsing. |
| **Total Future Opportunity** | **66.07 GB** | **20.00 GB - 33.00 GB** | — | — | **Potential to reach 40+ GB free on E: with operator guidance.** |

---

## 2. Operator Decision & Command Protocols

If the operator elects to execute any of these candidates, the sanctioned commands are provided below:

### Protocol A: Compress VS Code Extensions (Safe / Non-Destructive)
```powershell
compact /c /s:"E:\Migrated_C_Drive\.vscode\extensions" *
```
*Expected result:* 2.2 GB physical space recovered immediately without deleting any extensions.

### Protocol B: Prune Docker Builder & Unused Images (Requires Docker running)
```powershell
docker builder prune -a -f
docker image prune -a -f
# Followed by VHDX compact
wsl --shutdown
# In elevated diskpart: select vdisk file="E:\Docker\wsl-data\ext4.vhdx" -> compact vdisk
```

### Protocol C: Reclaim ULVO Unreferenced Python Cache Blobs
```powershell
# Verify candidates with zero mutations
ulvo cache ls --json
# Review eligibility before applying retention policy
```
