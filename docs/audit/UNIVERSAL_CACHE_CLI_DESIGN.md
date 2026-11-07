# ULVO Universal Cache CLI Architecture & Design Specification

**Specification Version:** 2.0.0  
**Status:** IMPLEMENTED & QUALIFIED  
**Date:** November 7, 2026  
**Implementation Branch:** `codex/universal-cache-compression-experiments`  
**Target Repository:** `E:\Workspace\Active\ULVO`  

---

## 1. Executive Overview

ULVO's cache management architecture consolidates heterogeneous developer caches (Python uv/pip, Rust Cargo target/registry, Node npm/npx, C/C++ build objects, Ruby gems/pacman, Java Maven/Gradle, Go pkg/mod, and .NET NuGet) under a single, unified, and cryptographically verified control plane.

Prior implementations relied on fragmented, language-specific scripts with inconsistent flags, destructive execution without preflight checks, and lack of verifiable receipts. The Universal Cache CLI provides:
1. **Uniform Ergonomics:** Consistent commands (`ulvo cache ls`, `ulvo cache clear`, `ulvo cache history`, `ulvo logs`).
2. **Preview-by-Default (Two-Phase Execution):** A clear invocation generates a cryptographically signed cleanup plan without touching disk. Applying the plan requires explicit `--apply --plan <PLAN_ID>` confirmation.
3. **Ecosystem Filtering & Aggregation:** Cleanups can target specific ecosystems (`--python`, `--rust`, `--node`, `--cpp`, `--ruby`, `--java`, `--go`, `--dotnet`) or span all configured ecosystems via `--all`.
4. **Link-Count & Active-Process Safety:** The execution engine verifies that target items are disposable, unreferenced by active process leases, and comply with single-link invariants (`nNumberOfLinks == 1`).
5. **Auditable Receipts:** Every applied operation generates an immutable JSON receipt logged to `vault/registry/cache_receipts.json` and mirrored in the structured DiagnosticStore.

---

## 2. CLI Command Surface & Syntax

The CLI exposes operations through both standard subcommand structures and daily ergonomic aliases:

### 2.1 Inspection (`ulvo cache ls`)
Lists all detected cache roots, active ecosystems, disposable file counts, and reclaimable bytes.
```bash
# Human-readable tabular format
ulvo cache ls

# Machine-readable structured JSON format
ulvo cache ls --json
```

**JSON Output Schema:**
```json
{
  "timestamp": "2026-11-07T15:30:00Z",
  "roots": [
    {
      "ecosystem": "python",
      "path": "E:\\Workspace\\Active\\ULVO\\vault\\packages\\python\\uv-cache",
      "disposable_files": 131778,
      "reclaimable_bytes": 17748474880,
      "status": "CONFIGURED"
    },
    {
      "ecosystem": "rust",
      "path": "E:\\Workspace\\Active\\ULVO\\target",
      "disposable_files": 26876,
      "reclaimable_bytes": 11217699200,
      "status": "CONFIGURED"
    }
  ],
  "total_disposable_files": 158654,
  "total_reclaimable_bytes": 28966174080
}
```

### 2.2 Preview & Plan Generation (`ulvo cache clear`)
Previewing candidates generates a deterministic HMAC-SHA256 authenticated plan file under `vault/registry/cache_plans/<plan_id>.json`.
```bash
# Preview all configured ecosystem caches
ulvo cache clear --all

# Preview specific ecosystem
ulvo cache clear --python
ulvo cache clear --rust
ulvo cache clear --node
ulvo cache clear --ruby
ulvo cache clear --cpp
ulvo cache clear --java

# Preview using explicit ecosystem option
ulvo cache clear --ecosystem python
```

**Console Output Contract:**
```
======================================================================
                  ULVO CACHE CLEANUP PLAN PREVIEW
======================================================================
Plan ID:       plan_20261107_153502_a1b2c3d4
Generated At:  2026-11-07T15:35:02Z
Expires At:    2026-11-07T15:50:02Z (Valid for 15 minutes)
Scope:         Ecosystem: python

Target Items:
  [Python] archive-v0/torch-2.14.0+cu130 (2,810,183,680 bytes, 18,412 files)
  [Python] archive-v0/torch-2.5.1+cu121  (4,244,635,648 bytes, 24,190 files)
  [Python] archive-v0/torch-2.14.0-cpu   (  440,401,920 bytes,  3,104 files)

Summary:
  Eligible Candidates:  3 packages (45,706 files)
  Estimated Recovery:   7.495 GB (7,495,221,248 bytes)

NOTE: This is a preview. No files have been deleted.
To execute this plan, run:
  ulvo cache clear --apply --plan plan_20261107_153502_a1b2c3d4
======================================================================
```

### 2.3 Plan Execution (`ulvo cache clear --apply --plan <PLAN_ID>`)
Executes the staged plan after verifying HMAC integrity, timestamp validity, single-link safety, and file presence.
```bash
ulvo cache clear --apply --plan plan_20261107_153502_a1b2c3d4
```

### 2.4 History & Audit Logging (`ulvo cache history` and `ulvo logs`)
Inspects previous cleanup receipts, reclaimed space, and execution status.
```bash
# Formatted audit table
ulvo cache history

# Structured JSON history
ulvo cache history --json

# Query command diagnostics
ulvo logs
ulvo logs show <OPERATION_ID>
```

---

## 3. Two-Phase Execution & State Machine

```
   [User Request]
          │
          ▼
   ┌──────────────────────────────────────────────┐
   │ Phase 1: Preflight Scan & Plan Generation   │
   │ 1. Validate authorized disposable roots     │
   │ 2. Enumerate candidates matching criteria   │
   │ 3. Check nNumberOfLinks == 1                 │
   │ 4. Check active process locks/leases         │
   │ 5. Compute HMAC-SHA256 signature            │
   │ 6. Write plan file (<15 min TTL)             │
   └──────────────────────────────────────────────┘
          │
          ├────────► Output Preview Receipt (No disk mutations)
          │
   [User Reviews & Authorizes]
          │
          ▼
   ┌──────────────────────────────────────────────┐
   │ Phase 2: Execution & Verification           │
   │ 1. Read plan file & re-compute HMAC          │
   │ 2. Check plan expiration timestamp           │
   │ 3. Re-verify each candidate link count       │
   │ 4. Perform atomic deletion via OS unlinking  │
   │ 5. Record actual freed bytes                 │
   │ 6. Append immutable receipt to registry      │
   │ 7. Emit structured DiagnosticStore entry     │
   └──────────────────────────────────────────────┘
          │
          ▼
   [Immutable Receipt Returned]
```

---

## 4. Architectural Guarantees & Invariants

1. **Zero Silent No-Ops:** If an ecosystem is not configured or unsupported on the workstation (e.g. Go or .NET without local SDK roots), the command explicitly returns `NOT CONFIGURED` with an actionable status code rather than reporting 0 bytes silently.
2. **Authorized disposable Roots Enclosure:** Deletion logic strictly enforces canonical directory containment. Target paths outside recognized disposable cache roots (`uv-cache/archive-v0`, `target/debug/deps`, `msys64/var/cache/pacman/pkg`, `gem/cache`, `npm-cache/_npx`, `vault/scratch`) are rejected with `UnauthorizedRootViolation`.
3. **Hardlink Invariant Protection:** Under NTFS, hardlinked files share an identical `FileIndex`. Unlinking a file where `nNumberOfLinks > 1` may break other consumers if performed improperly, or fail to recover physical disk space. Candidate discovery checks `nNumberOfLinks == 1` for standalone dead caches, and verifies lease references for managed environments.
4. **Cryptographic Tamper-Proofing:** Plan IDs incorporate an HMAC signature derived from the machine GUID, timestamp, candidate list, and vault master key. Any manual editing of the plan JSON invalidates the HMAC and halts execution.
