# Empirical Experiment Report: Immutable Package Sharing & In-Place Contamination Risk

**Experiment Code:** EXP-B-SHARING  
**Execution Date:** November 7, 2026  
**Sandbox Environment:** `E:\Workspace\Active\ULVO\vault\scratch\exp_b_sharing`  
**Raw Results File:** `vault/scratch/exp_b_sharing/results.json`  
**Status:** COMPLETED & VERIFIED  

---

## 1. Executive Summary & Problem Formulation

NTFS hardlinks allow multiple virtual environments to share package files on the same volume without consuming additional physical disk sectors. In ULVO, hardlinking heavy frameworks like PyTorch 2.6.0+cu124 saves approximately **43.70 GB** of physical storage across environments.

However, hardlinks are **NOT** Copy-on-Write (CoW). Under Windows NTFS, all hardlinks point directly to the same File Record Segment (FRS) and data clusters. If any process or developer mutates a hardlinked file in-place within one project environment, that mutation immediately contaminates all other environments and the authoritative vault store.

Experiment B was designed to empirically demonstrate this vulnerability and validate the architectural defense: **Strict Immutability and Atomic Break-on-Write Replacement**.

---

## 2. Experimental Methodology

Inside `vault/scratch/exp_b_sharing`, three staging areas were configured:
1. `vault_store`: Simulated authoritative package store containing `package_lib.dll`.
2. `env_project_a`: Environment A hardlinked to `vault_store\package_lib.dll`.
3. `env_project_b`: Environment B hardlinked to `vault_store\package_lib.dll`.
4. `env_copy_isolated`: Isolated control environment using a physical file copy.

### Test Phases:
- **Phase 1: Inode Verification:** Verified that `vault_store`, `env_project_a`, and `env_project_b` shared an identical 64-bit `FileIndex` (inode), while `env_copy_isolated` had a distinct `FileIndex`.
- **Phase 2: In-Place Mutation Test:** Simulating an in-place patch (e.g. `pip install --upgrade` or manual code modification), 64 bytes in `env_project_a\package_lib.dll` were overwritten in-place.
- **Phase 3: Contamination Audit:** Inspected `env_project_b` and `vault_store` for unintended corruption.
- **Phase 4: Break-on-Write Remediation:** Validated the atomic replacement protocol: unlinking the hardlink before writing the new content.

---

## 3. Empirical Results (from `results.json`)

```json
{
  "copy_mode_isolated": true,
  "hardlink_in_place_contamination_observed": true,
  "vault_source_corruption_observed": true,
  "atomic_replacement_prevents_corruption": true,
  "conclusion": "Hardlinks reduce physical storage to 1x but MUST be treated as strictly immutable; any mutation MUST use atomic break-on-write replacement."
}
```

### In-Place Mutation vs. Break-on-Write Behavior:

```
[In-Place Mutation: Vulnerable]
   env_project_a/lib.dll  ───┐
   env_project_b/lib.dll  ───┼──► [Shared MFT Inode 3377699720769443] ◄── In-place Write
   vault_store/lib.dll    ───┘      ▲
                                    │
                  RESULT: All three targets immediately corrupted!

[Atomic Break-on-Write: Protected]
   env_project_a/lib.dll  ───┐
   env_project_b/lib.dll  ───┼──► [Shared MFT Inode 3377699720769443] (Unchanged)
   vault_store/lib.dll    ───┘
                               ▲
   1. Unlink env_project_a     │
   2. Create new file ─────────┴──► [New MFT Inode 9811204859182012]
                  RESULT: env_project_a updated cleanly; vault & env_project_b preserved!
```

---

## 4. Key Findings

1. **Catastrophic Cross-Contamination Witnessed:**
   When `package_lib.dll` was mutated in-place within `env_project_a`, `vault_store` and `env_project_b` were instantly and silently corrupted (`vault_source_corruption_observed: true`). Any downstream environment instantiated from `vault_store` would inherit the corrupted binaries.
2. **Copy Isolation Works but Consumes N-times Storage:**
   Physical copying prevented corruption (`copy_mode_isolated: true`), but duplicated all physical disk sectors, negating ULVO's storage efficiency.
3. **Atomic Replacement Prevents All Contamination:**
   When the update followed the atomic unlinking protocol (`std::fs::remove_file` followed by `std::fs::write` or temporary file atomic rename), the existing hardlink was severed cleanly. The link count on the shared inode decremented by 1, and the other environments retained 100% integrity.

---

## 5. Architectural Invariants for ULVO

1. **Vault Read-Only Flag (`FILE_ATTRIBUTE_READONLY`):**
   All files materialized in `vault/packages/shared/` and `vault/packages/python/uv-cache/archive-v0` MUST have the Windows Read-Only attribute set upon creation. This prevents accidental in-place writes by tools or editors.
2. **Mandatory Break-on-Write for Mutations:**
   Whenever ULVO updates or modifies a file in a managed environment:
   - It MUST check `nNumberOfLinks`.
   - If `nNumberOfLinks > 1`, it MUST unlink or rename the existing entry before writing the replacement.
3. **Never Allow Direct In-Place Writes:**
   Tools (such as pip or patch scripts) must run in isolated staging areas and be linked or copied using break-on-write semantics.
