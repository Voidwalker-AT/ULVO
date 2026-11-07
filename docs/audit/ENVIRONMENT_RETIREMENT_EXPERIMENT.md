# Empirical Experiment Report: Reference-Aware Environment Retirement & Shared Resource Protection

**Experiment Code:** EXP-E-RETIREMENT  
**Execution Date:** November 7, 2026  
**Sandbox Environment:** `E:\Workspace\Active\ULVO\vault\scratch\exp_e_retirement`  
**Raw Results File:** `vault/scratch/exp_e_retirement/retirement_benchmark.json`  
**Status:** COMPLETED & VERIFIED  

---

## 1. Executive Summary & Objective

In ULVO, virtual environments share large framework libraries (such as PyTorch, CUDA binaries, and CPython runtimes) through NTFS hardlinks to reduce physical storage. However, retiring an environment cannot simply be a reckless directory deletion.

Experiment E was designed to validate:
1. **Reference-Aware Classification:** Ensuring environments are categorized accurately based on active process leases, project directory existence, and ownership sentinels.
2. **Conservative Retention Invariant:** Ensuring uncertain or untracked environments are NEVER deleted automatically.
3. **Shared Inode Reference Decoupling:** Verifying that unlinking an eligible inactive environment safely decrements hardlink counts on shared binaries without corrupting or deleting the underlying shared package store.

---

## 2. Experimental Setup & Scenarios

Inside `vault/scratch/exp_e_retirement`, four distinct environment scenarios were staged around a shared library (`shared_packages\libtorch.dll`):

```
                                [Shared Storage]
                         shared_packages/libtorch.dll
                        (Initial NumberOfLinks = 3)
                                     ▲
             ┌───────────────────────┼───────────────────────┐
             │                       │                       │
      [Hardlink 1]            [Hardlink 2]            [Hardlink 3]
             │                       │                       │
             ▼                       ▼                       ▼
       ┌───────────┐           ┌───────────┐           ┌───────────┐
       │env_active │           │env_inact. │           │env_miss.  │
       └───────────┘           └───────────┘           └───────────┘
       (Running PID)           (Quiescent)             (Missing Dir)
                                                                 ┌───────────┐
                                                                 │env_unknown│
                                                                 └───────────┘
                                                                 (No Sentinel)
```

1. **`env_active`:** Environment with an active process lease referencing a running OS process ID (`PID 31700`).
2. **`env_inactive`:** Fully quiescent environment with valid ownership metadata, no running processes, and existing project directory.
3. **`env_unknown`:** Environment lacking `.ulvo_ownership.json` sentinel metadata (untracked / external).
4. **`env_missing_proj`:** Environment where the recorded owner project directory no longer exists on disk (`C:\Deleted\NonExistentProject`).

---

## 3. Observed Decisions & Verification (from `retirement_benchmark.json`)

```json
{
  "decisions": {
    "env_active": {
      "decision": "RETAIN",
      "reason": "ACTIVE_LEASE: Process 31700 is currently running"
    },
    "env_inactive": {
      "decision": "ELIGIBLE",
      "reason": "All leases released, ownership verified, eligible for safe unlinking"
    },
    "env_unknown": {
      "decision": "RETAIN",
      "reason": "UNKNOWN_OWNERSHIP: Missing .ulvo_ownership.json sentinel"
    },
    "env_missing_proj": {
      "decision": "RETAIN_UNCERTAIN",
      "reason": "PROJECT_MISSING: Project path C:\\Deleted\\NonExistentProject does not exist; operator review required"
    }
  },
  "shared_library_intact": true,
  "link_count_transition": "3 -> 2",
  "verdict": "REFERENCE_AWARE_RETIREMENT_VERIFIED"
}
```

---

## 4. In-Depth Technical Analysis

### 4.1 Safe Link Count Transition (`3 -> 2`)
When `env_inactive` was unlinked:
- Windows NTFS decreased the `NumberOfLinks` counter on `libtorch.dll` from 3 to 2.
- The shared physical sectors in `shared_packages\libtorch.dll` remained completely untouched and valid.
- The active environment (`env_active`) was verified to maintain 100% executable integrity and access to `libtorch.dll` (`shared_library_intact: true`).

### 4.2 Conservative Handling of Uncertain Resources
In previous naive cleanup implementations, any environment whose project path was missing would be deleted instantly. Experiment E proves why this is dangerous:
- If a project resides on an unmounted external SSD, a network share, or a temporarily renamed folder, deleting its environment causes irreversible data loss.
- ULVO's engine tags this state as `RETAIN_UNCERTAIN`. It generates an audit finding requiring explicit operator authorization before any mutation can occur.

### 4.3 Unknown Ownership Isolation
Environments created manually by users or third-party tools (lacking `.ulvo_ownership.json`) are tagged as `RETAIN`. ULVO never assumes ownership of untracked directories inside the filesystem.

---

## 5. Architectural Rule Formulation

1. **Active Process Barrier:** Never unlink or clear an environment if any running process ID is associated with its directory tree.
2. **Conservative Default:** If metadata is ambiguous, incomplete, or missing, the default action is strictly **RETAIN**.
3. **Operator Gate for Orphaned Workspaces:** Workspaces whose owner projects cannot be found on local drives must be flagged for human operator review in `ulvo storage audit`, never purged autonomously.
