# ULVO Cache Governance Security Threat Model (STRIDE)

**Status:** APPROVED & VERIFIED  
**Date:** 2026-11-07  
**Branch:** `codex/cache-governance-hardening-qualification`  
**Commit:** `78b3e0c`  
**Auditor:** Specialized Security & Systems Engineering Team  

---

## 1. Executive Summary & System Boundary

The ULVO Cache Reclamation and Diagnostic Logging subsystem executes storage reclamation operations across workstation repositories and runtime vaults. Given that cache deletion permanently removes data from secondary storage, and diagnostic logging captures process execution traces, this subsystem operates at a critical privilege and safety boundary.

### Target Subsystems Evaluated
1. **Cache Planning Engine (`ulvo cache clear` dry-run)**: Classifies vault caches, queries NTFS hardlinks, generates JSON cleanup plans with candidate file lists.
2. **Cache Execution Engine (`ulvo cache clear --apply --plan <id>`)**: Validates plan integrity, acquires vault locks, and unlinks approved candidate files.
3. **Diagnostic Audit Logger (`ulvo logs`, `DiagnosticStore`)**: Intercepts CLI invocations, redacts sensitive parameters, logs structured JSONL records, exports diagnostics.
4. **Win32 Reparse & Filesystem Interface (`ulvo-adapters::fs_identity`)**: Queries volume serial numbers, file indices, link counts, and performs atomic handle-pinned unlinking.

---

## 2. STRIDE Threat Matrix & Mitigations

| Threat Category | Specific Threat Description | Pre-Mitigation Risk | Architectural & Cryptographic Mitigation | Post-Mitigation Status |
| :--- | :--- | :--- | :--- | :--- |
| **Spoofing (S)** | **Forged Cleanup Plan Injection**: An unprivileged user or malicious script places an arbitrary JSON plan into `<vault>/operations/cache/plans/` targeting arbitrary system files. | **CRITICAL** | **Vault HMAC-SHA256 Authentication**: Cleanup plans must bear an HMAC computed using a secret key located in `<vault>/credentials/vault_internal.key` (with restricted ACLs). Any plan lacking a valid signature or modified after generation is rejected with `AuditPlanIntegrityTampered`. | **MITIGATED** |
| **Tampering (T)** | **TOCTOU Symlink / Junction Substitution**: Between dry-run plan generation and execution, an attacker replaces a candidate directory or file with a reparse point (junction/symlink) pointing to protected source code or OS binaries. | **CRITICAL** | **Kernel Handle-Verified Deletion (`FILE_DISPOSITION_INFO`)**: Files are opened with `FILE_FLAG_OPEN_REPARSE_POINT` and `FILE_FLAG_BACKUP_SEMANTICS`. Prior to unlinking, the kernel file identity (Volume Serial, File Index) is compared against `ExpectedFileIdentity`. Deletion is scheduled via `SetFileInformationByHandle` directly on the verified handle. Reparse points are rejected. | **MITIGATED** |
| **Tampering (T)** | **Plan Modification / Parameter Alteration**: Modifying `allocated_bytes`, `expires_at_unix`, or `candidates` inside `<plan_id>.json` to expand scope or bypass expiration. | **HIGH** | The entire plan payload is verified against `plan.hmac_sha256`. Modifying any field invalidates the HMAC digest. | **MITIGATED** |
| **Tampering (T)** | **Concurrent Execution / Plan Replay Race**: Two simultaneous invocations of `ulvo cache clear --apply` attempting to execute the same plan concurrently, causing double-unlinking races. | **HIGH** | **Lock-First Atomic Claim**: Execution requires obtaining `cleanup.lock` via non-shared OS lock, followed by atomic atomic rename from `<plan_id>.json` to `<plan_id>.in_progress`. Replays encounter `NotFound` or lock contention and fail closed. | **MITIGATED** |
| **Repudiation (R)** | **Unattested Deletion Operations**: Inability to reconstruct which files were deleted, when, and under what plan authorization. | **MEDIUM** | **Cryptographic Cleanup Receipts**: Every execution outputs a structured `CleanupReceipt` signed with `receipt_sha256` capturing unlinked file identities, unlinked allocated bytes, failure logs, and caller timestamp. Persisted in `<vault>/operations/cache/receipts/`. | **MITIGATED** |
| **Information Disclosure (I)** | **Command Line Credential Leakage in Audit Logs**: Passwords, tokens, or auth headers passed via CLI flags (e.g. `--token <secret>` or `https://user:pass@registry`) written to disk in plain text. | **HIGH** | **Stateful Positional & URL Sanitization**: `DiagnosticStore` enforces two-token lookahead redaction for separated sensitive flags (`-p`, `--password`, `--token`, `--secret`, etc.), in-place key-value scrubbing, URL userInfo stripping (`user:pass@` -> `user:***@`), and `%USERPROFILE%` path masking. | **MITIGATED** |
| **Denial of Service (D)** | **Offline Toolchain & Runtime Starvation**: Wiping uv download caches (`wheels-v7`, `sdists-v10`, `simple-v26`) destroying air-gapped environment creation capabilities. | **CRITICAL** | **Semantic Reclassification**: Core uv distribution and metadata caches are designated `UlvoOwnedShared` (`is_disposable = false`), completely excluded from plan generation and reclamation budgets. Only unreferenced `archive-v0` zip unpack caches and `scratch/` artifacts are disposable. | **MITIGATED** |
| **Elevation of Privilege (E)** | **Reparse Point Path Traversal Out-of-Bounds**: Injecting relative `..` sequences or junctions to escape the vault boundary and delete host OS files. | **CRITICAL** | **Candidate Boundary Confinement**: `apply_cleanup_plan` asserts canonical path prefix matches only `<vault>/packages/python/uv-cache/archive-v0` or `<vault>/scratch/`. Any candidate touching `environments/`, `cas/`, or system drives is rejected immediately. | **MITIGATED** |

---

## 3. Data Flow & Security Boundaries

```mermaid
flowchart TD
    subgraph UserSpace["User / CLI Process"]
        CLI["ulvo cache clear --apply --plan <id>"]
    end

    subgraph SecurityBoundary["ULVO Core Security Perimeter"]
        LockMgr["Exclusive Lock Manager (cleanup.lock)"]
        HMACVerifier["HMAC-SHA256 Plan Authenticator"]
        AtomicRenamer["Atomic Plan Claimer (.in_progress)"]
        BoundaryConfiner["Boundary Confinement Check"]
        BidirectionalCounter["Bidirectional Disk File Count Verifier"]
    end

    subgraph KernelBoundary["Windows Kernel / NTFS (ulvo-adapters)"]
        HandleOpen["NtCreateFile / ReOpenFile (No Reparse Follow)"]
        IdentityCheck["GetFileInformationByHandleEx (VolumeSerial, FileIndex, LinkCount)"]
        AtomicDisposition["SetFileInformationByHandle (FILE_DISPOSITION_INFO)"]
        PruneDirs["Bottom-Up Non-Recursive Directory Pruning"]
    end

    CLI --> LockMgr
    LockMgr --> HMACVerifier
    HMACVerifier --> AtomicRenamer
    AtomicRenamer --> BoundaryConfiner
    BoundaryConfiner --> BidirectionalCounter
    BidirectionalCounter --> HandleOpen
    HandleOpen --> IdentityCheck
    IdentityCheck -->|Identity Match & LinkCount == 1| AtomicDisposition
    IdentityCheck -->|Mismatch or LinkCount > 1| AbortFile["Skip File & Record In Receipt"]
    AtomicDisposition --> PruneDirs
```

---

## 4. Residual Risks & Operational Governance

1. **NTFS Journal Rollback**: If the host system loses power during bottom-up directory pruning, empty directories may remain. This does not cause data loss or corruption, as candidate files were already safely unlinked.
2. **Antivirus Lock Interference**: Third-party endpoint protection (AV/EDR) scanners holding transient open handles on cache files will cause `FILE_DISPOSITION_INFO` to return `STATUS_CANNOT_DELETE` / `ACCESS_DENIED`. ULVO correctly records this as a partial failure in the receipt without crashing or marking the entire operation as corrupted.
3. **Vault Secret Rotation**: The vault internal HMAC key (`<vault>/credentials/vault_internal.key`) is generated on demand with 256 bits of OS entropy. If manually deleted, pending plans become invalid and require re-planning, maintaining fail-closed security.
