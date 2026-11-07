# VS Code Extension Live Compression Plan & Governance Approval

**Document ID:** `PLAN-COMPRESSION-VERIFICATION-20261108`  
**Target Root:** `E:\Migrated_C_Drive\.vscode\extensions`  
**Date:** 2026-11-08  
**Status:** PROPOSED FOR OPERATOR APPROVAL  

---

## 1. Executive Summary

In accordance with operator instructions (*"Prepare an exact live compression plan for approval — do NOT apply blanket live compression to all extensions without an approved plan"*), this document outlines the precise, staged execution plan to apply transparent NTFS compression (`compact /c`) to the largest eligible VS Code extension packages.

---

## 2. Extension Footprint & Eligibility Audit

| Extension Directory | Current Allocated Size | File Count | Classification | Recommended Action |
| :--- | :--- | :--- | :--- | :--- |
| **`openai.chatgpt-26.1007.21434-win32-x64`** | 1,384.88 MB (1.352 GB) | 19,633 | Active AI Extension | **Stage 1 Live Compression** |
| **`.da705229-de12-4fdc-b1eb-98881cde47f6`** | 847.88 MB (0.828 GB) | 2,365 | Stale In-Place Update Dir (OpenAI) | **Stage 2 Live Compression / Prune** |
| **`ms-mssql.mssql-1.45.1`** | 314.31 MB (0.307 GB) | 1,330 | Active SQL Extension | **Stage 3 Live Compression** |
| **`ms-mssql.mssql-1.44.0`** | 309.21 MB (0.302 GB) | 1,285 | Previous SQL Minor Version | **Stage 3 Live Compression** |
| **All Other Extensions (<100 MB each)** | ~550 MB total | ~40,000 | Core language servers, themes, tools | **Excluded (Low ROI / High file churn)** |

---

## 3. Staged Live Compression Protocol

### Pre-Requisites Before Live Execution
1. Ensure all `Code.exe` processes are terminated (`taskkill /F /IM Code.exe` if running).
2. Verify persistent mode is set (`vscode-lite` or `vscode-full`).
3. Capture pre-compression volume free space on E:.

### Stage 1: OpenAI ChatGPT Live Compression
- **Command:** `compact /c /s:E:\Migrated_C_Drive\.vscode\extensions\openai.chatgpt-26.1007.21434-win32-x64 /i`
- **Expected Runtime:** ~25 seconds.
- **Expected Space Recovery:** **~550 MB**.
- **Post-Step Verification:** Execute `code.cmd --list-extensions` and verify ChatGPT loads cleanly.

### Stage 2: Stale Update Directory `.da705229...`
- **Investigation Finding:** Confirmed as an OpenAI ChatGPT update staging directory (v26.721.41059).
- **Recommended Action:**
  - Option A: Apply `compact /c /s` to recover ~340 MB physically while retaining folder.
  - Option B: If verified obsolete by operator, safely delete to recover 847 MB directly.

### Stage 3: MSSQL Extension Versions
- **Command:**
  - `compact /c /s:E:\Migrated_C_Drive\.vscode\extensions\ms-mssql.mssql-1.45.1 /i`
  - `compact /c /s:E:\Migrated_C_Drive\.vscode\extensions\ms-mssql.mssql-1.44.0 /i`
- **Expected Space Recovery:** **~250 MB**.

---

## 4. Operator Confirmation Gate

This plan is submitted for operator review. No live blanket compression has been applied to `E:\Migrated_C_Drive\.vscode\extensions` during this turn.
Upon approval, execution can proceed via a single automated batch command.
