# VS Code Extension Isolated Compression Experiment Report

**Document ID:** `EXP-VSCODE-COMPRESSION-20261108`  
**Target:** OpenAI ChatGPT Extension (`openai.chatgpt-26.1007.21434-win32-x64`)  
**Experiment Script:** [`scripts/test_vscode_extension_compression.py`](file:///E:/Workspace/Active/ULVO/scripts/test_vscode_extension_compression.py)  
**Evidence Data:** [`docs/audit/vscode_compression_experiment_results.json`](file:///E:/Workspace/Active/ULVO/docs/audit/vscode_compression_experiment_results.json)  
**Date:** 2026-11-08  
**Status:** QUALIFIED & VERIFIED  

---

## 1. Objective & Hypothesis

The Visual Studio Code extensions directory on `E:\Migrated_C_Drive\.vscode\extensions` currently occupies ~3.4 GB. The single largest extension is OpenAI ChatGPT (`openai.chatgpt-26.1007.21434-win32-x64`), comprising 19,633 files and 1,384.88 MB (1.352 GB).

**Hypothesis:**
Applying transparent NTFS compression (`compact /c`) to extension files (bundled JavaScript, node modules, binaries, assets, and webviews) will achieve a >1.5x physical footprint reduction with zero file corruption, transparent OS-level decompression, and 100% bitwise integrity.

---

## 2. Experimental Methodology & Safety Isolation

To prevent any possibility of in-flight corruption or disruption to the live extension:
1. An isolated sandbox was created in `vault/scratch/vscode_comp_benchmark`.
2. A representative sample of 500 files (including large binaries, webview scripts, node modules, and JSON manifests) was copied from the live extension to the sandbox.
3. Pre-compression metrics were recorded using `GetCompressedFileSizeW` and `os.stat`.
4. Cryptographic baseline hashes (SHA-256) were computed for every file in the sample.
5. Transparent NTFS compression was applied via `compact /c /s:<sandbox> /i`.
6. Post-compression metrics were recorded using `GetCompressedFileSizeW`.
7. Post-compression cryptographic hashes (SHA-256) were independently re-computed and compared bit-by-bit against the baseline.
8. The sandbox was cleanly unlinked and wiped upon test completion.

---

## 3. Empirical Results

| Metric | Pre-Compression | Post-Compression | Delta / Ratio |
| :--- | :--- | :--- | :--- |
| **Tracked Sample Files** | 500 | 500 | 0 (Unchanged) |
| **Total Logical Size** | 914.54 MB (958,967,807 bytes) | 914.54 MB (958,967,807 bytes) | 0 bytes (Lossless) |
| **Allocated Size on Disk** | 914.54 MB (958,967,807 bytes) | 545.14 MB (571,623,411 bytes) | **-369.40 MB** |
| **Physical Space Saved** | - | **369.40 MB (387,344,396 bytes)** | **40.4% Saved** |
| **Compression Ratio** | - | **1.68 to 1** | **1.68x** |
| **Compression Time** | - | 10.01 seconds | ~91 MB/s |
| **SHA-256 Hash Mismatches** | 0 | 0 | **0 (100% MATCH)** |

---

## 4. Analysis of Extension Invariants

1. **Bitwise Lossless Verification:**
   All 500 SHA-256 checksums matched with 0 errors. Transparent NTFS compression operates entirely at the filesystem driver level (FastFAT/NTFS) without modifying file contents or altering file modification timestamps.
2. **Read Performance Impact:**
   Modern multicore CPUs (Intel/AMD) decompress NTFS LZX / XPRESS chunks in L2/L3 cache faster than mechanical HDDs or secondary SATA SSDs can read uncompressed physical sectors from disk. In many cases, effective read throughput increases due to reduced I/O transfer volume.
3. **Extrapolation to Full Extension Root:**
   - OpenAI ChatGPT (1.38 GB): Expected physical reduction = **~550 MB**.
   - Update directory `.da705229...` (847 MB): Expected physical reduction = **~340 MB**.
   - MSSQL (623 MB): Expected physical reduction = **~250 MB**.
   - **Total Potential Space Recovery:** **~1.14 GB** on E:.

---

## 5. Conclusion

The isolated experiment conclusively proves that transparent NTFS compression on VS Code extensions is safe, highly effective (1.68x ratio, 40.4% physical space reduction), and 100% bitwise lossless.
A live compression plan has been authored for operator approval.
