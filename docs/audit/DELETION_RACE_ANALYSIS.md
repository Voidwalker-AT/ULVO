# ULVO Cache Deletion Race & TOCTOU Analysis

**Status:** APPROVED & VERIFIED  
**Date:** 2026-11-07  
**Branch:** `codex/cache-governance-hardening-qualification`  
**Commit:** `78b3e0c`  
**Auditor:** Specialized Systems & Security Engineering Reviewer  

---

## 1. The Threat of Filesystem Race Conditions (TOCTOU)

In automated storage reclamation systems, a critical failure mode is the **Time-Of-Check to Time-Of-Use (TOCTOU)** race condition.

When an engine performs:
1. **Inspection Step**: Read metadata, check hardlink count, verify file path.
2. **Interval**: Seconds, minutes, or hours (in human-reviewed plans) elapse.
3. **Execution Step**: Issue deletion command by file path string (`std::fs::remove_file` or `std::fs::remove_dir_all`).

During this interval, several catastrophic events can occur:
- **Reparse Point Substitution**: An adversary replaces a directory with an NTFS junction or directory symlink pointing to `%SystemRoot%` or source code.
- **Concurrent Ingestion**: A build tool or user workflow drops an unreviewed source file, dataset, or config into the directory scheduled for deletion.
- **Hardlink Increment**: Another process creates a hardlink to a candidate file, making it an active shared resource (`link_count > 1`).
- **File Replacement**: A file is modified or replaced with different content, but retains the same filename.

---

## 2. Fatal Flaws in Recursive Deletion (`remove_dir_all`)

The standard library `std::fs::remove_dir_all` implementation walks the filesystem hierarchy and removes entries.

In high-concurrency or adversarial environments, `remove_dir_all` exhibits two dangerous properties:
1. **Unconditional Destruction of Unreviewed Files**: If 10 files were planned for deletion, but 1 new file was created immediately before execution, `remove_dir_all` blindly destroys all 11 files without detection.
2. **Reparse Point Traversal Vulnerability**: Depending on the runtime implementation and flags, walking directory trees with reparse points can lead to unexpected traversal outside the target sandbox.

**Invariant**: ULVO must never use recursive `remove_dir_all` for cache reclamation.

---

## 3. The Hardened Handle-Pinned Deletion Protocol

To eliminate TOCTOU races, ULVO implemented a two-phase kernel-pinned unlinking protocol in `crates/ulvo-adapters/src/fs_identity.rs` and `crates/ulvo-services/src/cache_governance.rs`.

```mermaid
sequenceDiagram
    autonumber
    participant Engine as Cache Reclamation Engine
    participant Adapter as Win32 fs_identity Adapter
    participant Kernel as Windows NT Kernel / NTFS

    Engine->>Engine: Count on-disk files vs Candidate expected_identities
    alt Count Mismatch (Unreviewed File Present)
        Engine-->>Engine: ABORT Candidate (Preserve Files)
    end

    Engine->>Adapter: delete_verified_file_exact(path, expected_identity)
    Adapter->>Kernel: CreateFileW(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
    Kernel-->>Adapter: Pinned File Handle (h)

    Adapter->>Kernel: GetFileInformationByHandle(h)
    Kernel-->>Adapter: Observed VolumeSerial, FileIndex, LinkCount, Attributes

    Adapter->>Adapter: Verify: Attributes != ReparsePoint
    Adapter->>Adapter: Verify: VolumeSerial == Expected.VolumeSerial
    Adapter->>Adapter: Verify: FileIndex == Expected.FileIndex
    Adapter->>Adapter: Verify: LinkCount == 1

    alt Verification Passed
        Adapter->>Kernel: SetFileInformationByHandle(h, FileDispositionInfo, DeleteFile=1)
        Kernel-->>Adapter: Success (Marked for Deletion on Close)
        Adapter->>Kernel: CloseHandle(h)
        Kernel->>Kernel: Atomic NTFS Unlink
        Adapter-->>Engine: Ok(Unlinked)
    else Verification Failed / Identity Mismatched
        Adapter->>Kernel: CloseHandle(h)
        Adapter-->>Engine: Err(IdentityChanged / LinkCountViolated)
    end

    Engine->>Adapter: prune_empty_dirs_bottom_up(root)
    Adapter->>Kernel: RemoveDirectoryW(empty_dir)
```

### 3.1 Kernel Handle Pinning (`delete_verified_file_exact`)
1. **Open Handle Without Reparse Follow**:
   The file is opened using Win32 `CreateFileW` with `FILE_FLAG_OPEN_REPARSE_POINT` and `FILE_FLAG_BACKUP_SEMANTICS`. If the target is a junction or symlink, the reparse point itself is opened, NOT the target.
2. **Attribute Verification**:
   The file attributes are checked. If `FILE_ATTRIBUTE_REPARSE_POINT` is present, deletion is rejected immediately.
3. **Identity & Link Count Verification on the Pinned Handle**:
   Via `GetFileInformationByHandle`, the kernel reports:
   - `dwVolumeSerialNumber`
   - `nFileIndexHigh` and `nFileIndexLow` (64-bit NTFS File ID)
   - `nNumberOfLinks`
   These values are verified against `ExpectedFileIdentity`. If the file was replaced, edited, moved, or if another process created a hardlink (`nNumberOfLinks > 1`), the check fails.
4. **Atomic Disposition (`FILE_DISPOSITION_INFO`)**:
   Instead of calling `DeleteFileW` by path string (which would reopen the path and introduce a race), `SetFileInformationByHandle` is called on the existing open handle with `FILE_DISPOSITION_INFO { DeleteFile: 1 }`.
5. **Atomic Unlink on Close**:
   Closing the handle causes NTFS to immediately release the file record and unallocate its clusters.

### 3.2 Bidirectional Disk File Count Check
Before processing files in a candidate directory, `apply_cleanup_plan` recursively counts all physical files currently existing on disk under that candidate.
If `actual_files_on_disk != cand.expected_identities.len()`:
- An unreviewed file was created after plan creation.
- The candidate is skipped completely, preserving the newly created file and logging an audit warning.

### 3.3 Bottom-Up Empty Directory Pruning
Once all candidate files have been individually verified and unlinked:
- Directories are collected and sorted descending by path depth (deepest subdirectories first).
- Each directory is pruned using `std::fs::remove_dir`.
- On Windows and POSIX, `remove_dir` is strictly non-recursive and **only** succeeds if the directory is completely empty (`ERROR_DIR_NOT_EMPTY`).
- If any file was skipped or unreviewed, `remove_dir` fails safely, leaving the directory structure and contents fully intact.

---

## 4. Verification Evidence

The race prevention protocol was tested through adversarial test fixtures:
- `test_unreviewed_file_in_directory_prevents_deletion`: Injecting an unreviewed file into a planned candidate directory prevents all file deletions under that candidate. (Passed)
- `test_changed_file_identity_refusal`: Mutating a file after plan generation causes `delete_verified_file_exact` to reject unlinking. (Passed)
- `test_locked_file_partial_cleanup`: A file locked by another process fails handle unlinking gracefully without aborting remaining valid candidates. (Passed)
- `test_active_and_shared_hardlink_cache_is_excluded`: Hardlinked files with `nNumberOfLinks > 1` are never planned or unlinked. (Passed)
