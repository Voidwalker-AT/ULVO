# E: Drive Forensic Storage Baseline

**Date:** 2026-11-07  
**Volume:** `E:\`  
**Filesystem:** NTFS  
**Sector / Cluster Allocation:** 4,096 bytes per cluster  
**Total Volume Capacity:** 223,279,575,040 bytes (207.945 GiB / 223.280 GB)  
**Initial Free Space:** 11,409,907,712 bytes (10.626 GiB / 11.410 GB)  
**Initial Used Space:** 211,869,667,328 bytes (197.319 GiB / 211.870 GB)  
**Free Space Percentage:** 5.11%  

---

## 1. Executive Summary

A comprehensive, non-intrusive volume-wide scan of `E:\` was conducted prior to any mutations. The audit traversed all 53 top-level items on the volume. The top-level apparent logical volume was measured at **191.41 GiB** (plus NTFS metadata and system volume allocations).

The primary physical consumers on `E:\` were identified across five major functional groups:
1. **Active Development Workspaces:** `E:\Workspace` (66.22 GB apparent, 40.29 GB unique physical).
2. **Container & Virtualization Backends:** `E:\Docker` (18.66 GB) and `E:\WSL` (12.37 GB).
3. **AI Models & Deep Learning Weights:** `E:\AI_Models` (18.59 GB) and `E:\cache\huggingface` (12.59 GB).
4. **User Applications & Offline Entertainment:** `E:\pgames` (18.16 GB), `E:\vivaldi` (8.94 GB), `E:\Media` (5.28 GB), `E:\SteamLibrary` & `E:\Games` (4.36 GB).
5. **Migrated User Profiles & Tooling:** `E:\Migrated_C_Drive` (10.04 GB).

---

## 2. Comprehensive Top-Level Storage Inventory

The table below documents all 53 top-level items on `E:\` sorted by descending size:

| Item Name | Type | Logical Size (GB) | Logical Size (MB) | File Count | Category / Function |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `Workspace` | Directory | 66.22 | 67,807.13 | 489,120 | Active ULVO and Academic Workspaces |
| `Docker` | Directory | 18.66 | 19,109.80 | 38 | WSL2 Docker Desktop VHDX Virtual Disk |
| `AI_Models` | Directory | 18.59 | 19,036.78 | 157 | Local LLM and Diffusion Model Weights |
| `pgames` | Directory | 18.16 | 18,599.98 | 24,961 | Offline Gaming Installations |
| `cache` | Directory | 12.59 | 12,897.10 | 118 | HuggingFace and PyTorch Hub Models |
| `WSL` | Directory | 12.37 | 12,664.91 | 24 | Ubuntu WSL2 Distribution VHDX |
| `Migrated_C_Drive` | Directory | 10.04 | 10,277.56 | 32,841 | Migrated `.vscode`, `.codeium`, `.codex` |
| `vivaldi` | Directory | 8.94 | 9,150.32 | 14,354 | Vivaldi Browser User Profile & Caches |
| `ARCHIVE` | Directory | 5.87 | 6,014.28 | 452 | User Offline Archive Packages |
| `Media` | Directory | 5.28 | 5,409.84 | 453 | Stremio Local Cache & Media Files |
| `AI_Runtimes` | Directory | 2.82 | 2,890.38 | 37,926 | Standalone Local AI Execution Engines |
| `OllamaApp` | Directory | 2.76 | 2,829.41 | 1,418 | Ollama Local LLM Runner & Manifests |
| `Games` | Directory | 2.39 | 2,443.43 | 2,126 | Legacy Game Installations |
| `SteamLibrary` | Directory | 1.97 | 2,019.06 | 11 | Steam Client Cache & Common Files |
| `Drive_Cache` | Directory | 1.96 | 2,008.77 | 4,028 | Cloud Storage Local Cache |
| `vivaldi-ai` | Directory | 0.96 | 986.60 | 3,421 | Vivaldi On-Device AI Features |
| `AI-Tools` | Directory | 0.44 | 452.92 | 8,976 | Auxiliary Machine Learning Tooling |
| `AstraRun` | Directory | 0.28 | 288.62 | 21,304 | Standalone Astra Engine Build Tree |
| `System Volume Information` | System | 0.05 | 48.00 | 4 | Windows NTFS System Metadata |
| `AstraRun-1.0.0-windows.zip`| File | 0.04 | 42.17 | 1 | Compressed Standalone Archive |
| `$RECYCLE.BIN` | System | 0.00 | 1.48 | 12 | NTFS Recycle Bin Allocations |
| *Auxiliary Scripts & Stubs*| Files | <0.01 | 2.50 | 32 | Workspace Shell Scripts and Markers |

---

## 3. Storage Geometry & NTFS Attributes

- **Cluster Size:** 4,096 bytes (Standard Default).
- **Compression Support:** Supported (NTFS native per-file and per-directory compression).
- **Hardlink Support:** Native NTFS hardlinks utilized extensively by ULVO vault (`st_nlink > 1`).
- **Initial Headroom Hazard:** At 10.63 GB free, disk usage was at 94.89% capacity. Under 10 GB free on NTFS volumes on Windows causes severe file fragmentation, prevents large virtual memory paging adjustments, and blocks large machine learning model downloads or container layer expansions.
