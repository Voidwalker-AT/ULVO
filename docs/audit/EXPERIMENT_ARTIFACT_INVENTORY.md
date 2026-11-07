# Historical Experiment Artifact Inventory & Retirement Report

**Location:** `E:\Workspace\Active\ULVO\scripts\output`  
**Initial Directory Size:** 8,528.84 MB (~8.53 GB, 20,660 files)  
**Total Space Reclaimed:** **6,442.10 MB (~6.44 GB)**  
**Retained Directory Size:** ~2.08 GB (primarily compressed diagnostic dumps, summary reports, and evidence packages)  

---

## 1. Root Cause of Historical Accumulation

During major engineering milestones between October 24 and November 6, 2026, rigorous automated qualification harnesses were executed. These qualification suites simulated adversarial processes, crash consistency, and rollback mechanisms.

To test these failure modes safely, the harnesses created isolated mock project directories. Each test iteration copied the full suite of native binaries (`ulvo.exe` 8.4 MB, `ulvo-agent.exe` 7.2 MB, `ulvo-desktop.exe` 24.4 MB to 245 MB, and WebView2 runtime assemblies) into disposable directories. Because the test suites evaluated up to 10 retry cycles, dozens of identical binary payloads accumulated on disk:

```
scripts/output/agent-lifecycle-repair-20261105/
  ├── lifecycle-attempt1/ (15.59 MB)
  ├── lifecycle-attempt2/ (240.10 MB)
  ├── lifecycle-attempt3/ (255.95 MB)
  ├── lifecycle-attempt4/ (15.61 MB)
  ├── lifecycle-attempt5/ (255.99 MB)
  ├── lifecycle-attempt6/ (256.00 MB)
  ├── lifecycle-final-unicode-Ω-开发/ (256.01 MB)
  ├── lifecycle-ps7/ (256.00 MB)
  ├── frozen-pair-lifecycle/ (256.01 MB)
  ├── pair-fixtures/ (365.75 MB)
  └── temp/ (246.27 MB)
```
In this single folder, **2,488.03 MB** was consumed by redundant copies of the same test executables.

---

## 2. Inventory of Retired Artifacts

The following dead test runs and uncompressed redundant extractions were safely purged:

| Historical Folder | Retired Subdirectories / Items | Size Reclaimed | Files Reclaimed | Justification |
| :--- | :--- | :--- | :--- | :--- |
| `agent-lifecycle-repair-20261105` | `temp`, `frozen-pair-lifecycle`, `pair-fixtures`, `lifecycle-attempt*`, `lifecycle-final*`, `fresh shell*` | **2,488.03 MB** | 3,116 | Dead qualification mock runs. Final logs and `FINAL_REPORT.md` retained in parent directory. |
| `native-evidence-20261031` | `isolated-target` | **1,655.05 MB** | 3,684 | Dead standalone Cargo compilation directory from Oct 31 benchmark. All crate tarballs and reports preserved. |
| `single-root-consolidation-20261105` | `transaction-fixtures*`, `root-fixture*`, `deployment*`, `launcher-qualification` | **1,092.51 MB** | 248 | Dead transaction rollback fixtures. Final evidence zips and reports preserved. |
| `single-root-consolidation-independent-extraction-20261105` | Entire directory | **492.13 MB** | 1,265 | Redundant uncompressed duplicate extraction of `single-root-consolidation-20261105.zip`. |
| `acceptance-harness-repair-20261106` | `pair-fixtures`, `fresh-deployment-proposal*`, `binding-*`, `full-*` | **370.49 MB** | 884 | Dead harness test runs. Final reports preserved. |
| `approval-20261031` | `archive-verification*`, `webview-test-data` | **157.82 MB** | 402 | Disposable verification fixtures from Oct 31 release gate. |
| `beta1-remediation-20261024` | `final-acceptance*`, `preflight-acceptance` | **132.34 MB** | 210 | Disposable acceptance fixtures from Oct 24 release candidate. |
| `adoption-repair-20261031` | `archive-verification`, `final-verification` | **88.25 MB** | 136 | Disposable adoption verification runs. |
| `vault/scratch` | `exp_a_uv`, `exp_b_sharing`, `exp_c_compression`, `exp_d_cargo`, `exp_e_retirement` | **70.35 MB** | 373 | Finished experiment sandboxes. |
| **Total Reclaimed** | | **6,546.97 MB (~6.55 GB)** | **10,318** | **All source code, summary reports, and evidence packages strictly preserved.** |

---

## 3. Preservation Invariants Maintained

In accordance with engineering governance rules, the following assets were verified and untouched:
1. **Summary Reports & Decision Records:** Every `FINAL_REPORT.md`, `EVIDENCE_INDEX.md`, `COMPATIBILITY_MATRIX.json`, and audit journal was kept intact.
2. **Archived Evidence ZIPs:** `ulvo-single-root-consolidation-private-evidence-20261105.zip` (35.30 MB) and related evidence bundles remain in place.
3. **Source Code & Patches:** All baseline source repositories, migration diffs, and patches remain intact.
