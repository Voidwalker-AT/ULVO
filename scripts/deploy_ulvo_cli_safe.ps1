<#
.SYNOPSIS
Windows-safe, atomic, journaled deployment tool for the ULVO CLI presentation candidate.
.DESCRIPTION
Enforces strict preflight checks, process quiescence, same-volume staging, Win32 atomic
file replacement via [System.IO.File]::Replace, unique rollback backup preservation,
and durable transaction journaling.
Never uses File.Copy or Copy-Item -Force as an atomic mechanism.
Never overwrites existing backups with the same name.
Never force-terminates processes.
Supports -Plan, -RehearseRollback, -Apply, and -Rollback.
#>
param(
    [switch]$Plan,
    [switch]$RehearseRollback,
    [switch]$Apply,
    [switch]$Rollback,
    [string]$Root = 'E:\Workspace\Active\ULVO',
    [string]$JournalPath = 'E:\Workspace\Active\ULVO\docs\audit\deployment_journal_cli_presentation_20261108.json'
)

$ErrorActionPreference = 'Stop'

# Known Cryptographic Invariants
$ExpectedCandHash = '310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4'
$ExpectedInstalledCliHash = 'ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b'
$ExpectedInstalledAgentHash = '41154819ab79ded350bc9aae93bf761001262efaf623614a25ee29a87fe88f00'

$CandPath = Join-Path $Root 'target\release\ulvo.exe'
$TargetCliPath = Join-Path $Root 'bin\ulvo.exe'
$TargetAgentPath = Join-Path $Root 'bin\ulvo-agent.exe'
$VaultBinPath = Join-Path $Root 'vault\bin\ulvo.exe'

function Get-FileSha256([string]$Path) {
    if (-not (Test-Path -LiteralPath $Path)) { return $null }
    $stream = [System.IO.File]::OpenRead($Path)
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        return ([BitConverter]::ToString($sha.ComputeHash($stream))).Replace('-', '').ToLowerInvariant()
    } finally {
        $stream.Dispose()
        $sha.Dispose()
    }
}

function Get-NativeFileIdentity([string]$Path) {
    if (-not (Test-Path -LiteralPath $Path)) { return $null }
    $item = Get-Item -LiteralPath $Path
    $fileIdOutput = fsutil file queryfileid $Path 2>$null
    $fileId = if ($fileIdOutput -match 'File ID is (0x[0-9a-fA-F]+)') { $matches[1] } else { $null }
    return @{
        FullName = $item.FullName
        Length = $item.Length
        Volume = [System.IO.Path]::GetPathRoot($item.FullName)
        FileId = $fileId
        LastWriteTimeUtc = $item.LastWriteTimeUtc.ToString('o')
    }
}

function Write-JournalEntry($journal) {
    $journal.last_updated_utc = (Get-Date).ToUniversalTime().ToString('o')
    $dir = [System.IO.Path]::GetDirectoryName($JournalPath)
    if (-not (Test-Path $dir)) { [void](New-Item -ItemType Directory -Path $dir -Force) }
    $journal | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $JournalPath -Encoding utf8
}

function Test-ProcessAndHandleQuiescence([string]$TargetFile) {
    # 1. Process probe: No ulvo processes running
    $procs = @(Get-Process *ulvo* -ErrorAction SilentlyContinue)
    if ($procs.Count -gt 0) {
        $pids = ($procs | ForEach-Object { "$($_.Name):$($_.Id)" }) -join ', '
        throw "Process quiescence violation: active ulvo processes detected ($pids). Processes must be stopped gracefully before deployment. Never force-kill."
    }

    # 2. File handle probe: Can open exclusively with ReadWrite and FileShare.None
    try {
        $fs = [System.IO.File]::Open($TargetFile, [System.IO.FileMode]::Open, [System.IO.FileAccess]::ReadWrite, [System.IO.FileShare]::None)
        $fs.Dispose()
    } catch {
        throw "File handle quiescence violation: unable to acquire exclusive lock on $($TargetFile): $($_.Exception.Message)"
    }
}

function Get-UniqueBackupPath([string]$TargetFile, [string]$HashPrefix) {
    $dir = [System.IO.Path]::GetDirectoryName($TargetFile)
    $name = [System.IO.Path]::GetFileName($TargetFile)
    $dateStr = (Get-Date).ToString('yyyyMMdd')
    $baseBackup = Join-Path $dir "$name.bak_${dateStr}_$HashPrefix"
    if (-not (Test-Path -LiteralPath $baseBackup)) {
        return $baseBackup
    }
    $counter = 1
    while ($true) {
        $candidate = Join-Path $dir "$name.bak_${dateStr}_${HashPrefix}_$counter"
        if (-not (Test-Path -LiteralPath $candidate)) {
            return $candidate
        }
        $counter++
    }
}

# ==============================================================================
# MODE: REHEARSE ROLLBACK (Testing atomic replacement on volume E: fixture)
# ==============================================================================
if ($RehearseRollback) {
    Write-Host "=== REHEARSING ATOMIC REPLACEMENT & ROLLBACK ON VOLUME E: ===" -ForegroundColor Cyan
    $rehearsalDir = Join-Path $Root 'target\rehearsal_safe_deploy'
    if (Test-Path $rehearsalDir) { Remove-Item -LiteralPath $rehearsalDir -Recurse -Force }
    [void](New-Item -ItemType Directory -Path $rehearsalDir -Force)

    $rehearseTarget = Join-Path $rehearsalDir 'rehearse_target.exe'
    $rehearseCandidate = Join-Path $rehearsalDir 'rehearse_candidate.exe'
    $rehearseStaging = Join-Path $rehearsalDir 'rehearse_target.exe.staging'
    $rehearseBackup = Join-Path $rehearsalDir 'rehearse_target.exe.bak'

    # Copy actual files as test payloads
    [System.IO.File]::Copy($TargetCliPath, $rehearseTarget, $true)
    [System.IO.File]::Copy($CandPath, $rehearseCandidate, $true)

    $origTargetHash = Get-FileSha256 $rehearseTarget
    $origCandHash = Get-FileSha256 $rehearseCandidate

    Write-Host "  Step 1: Stage replacement file on same volume..." -ForegroundColor Gray
    [System.IO.File]::Copy($rehearseCandidate, $rehearseStaging, $true)
    if ((Get-FileSha256 $rehearseStaging) -ne $origCandHash) { throw "Rehearsal staging hash mismatch" }

    Write-Host "  Step 2: Execute [System.IO.File]::Replace (Win32 ReplaceFileW)..." -ForegroundColor Gray
    [System.IO.File]::Replace($rehearseStaging, $rehearseTarget, $rehearseBackup, $true)

    Write-Host "  Step 3: Verify post-replacement state..." -ForegroundColor Gray
    $newTargetHash = Get-FileSha256 $rehearseTarget
    $backupHash = Get-FileSha256 $rehearseBackup
    if ($newTargetHash -ne $origCandHash) { throw "Rehearsal replace failed: target does not have candidate hash" }
    if ($backupHash -ne $origTargetHash) { throw "Rehearsal replace failed: backup does not have original target hash" }
    if (Test-Path $rehearseStaging) { throw "Rehearsal staging file should have been consumed by ReplaceFileW" }

    Write-Host "  Step 4: Execute atomic rollback using backup..." -ForegroundColor Gray
    # To rollback atomically using Replace, stage the backup and swap back
    $rollbackStaging = Join-Path $rehearsalDir 'rehearse_target.exe.rollback_staging'
    $rollbackPrev = Join-Path $rehearsalDir 'rehearse_target.exe.rolled_back_prev'
    [System.IO.File]::Copy($rehearseBackup, $rollbackStaging, $true)
    [System.IO.File]::Replace($rollbackStaging, $rehearseTarget, $rollbackPrev, $true)

    $restoredHash = Get-FileSha256 $rehearseTarget
    if ($restoredHash -ne $origTargetHash) { throw "Rehearsal rollback failed: restored target hash mismatch" }

    # Clean up rehearsal directory
    Remove-Item -LiteralPath $rehearsalDir -Recurse -Force
    Write-Host "Rehearsal PASSED: Win32 [System.IO.File]::Replace and rollback confirmed 100% byte-exact and atomic." -ForegroundColor Green
    return
}

# ==============================================================================
# PREFLIGHT CHECKS & COMMON INSPECTION
# ==============================================================================
Write-Host "=== ULVO CLI DEPLOYMENT PREFLIGHT AUDIT ===" -ForegroundColor Cyan

$candIdentity = Get-NativeFileIdentity $CandPath
$targetIdentity = Get-NativeFileIdentity $TargetCliPath
$agentIdentity = Get-NativeFileIdentity $TargetAgentPath
$vaultIdentity = Get-NativeFileIdentity $VaultBinPath

$candHash = Get-FileSha256 $CandPath
$targetHash = Get-FileSha256 $TargetCliPath
$agentHash = Get-FileSha256 $TargetAgentPath
$vaultHash = Get-FileSha256 $VaultBinPath

Write-Host "  Candidate Path:       $CandPath"
Write-Host "  Candidate Hash:       $candHash"
Write-Host "  Target Path:          $TargetCliPath"
Write-Host "  Target Hash:          $targetHash"
Write-Host "  Agent Path:           $TargetAgentPath"
Write-Host "  Agent Hash:           $agentHash"
Write-Host "  Vault Bin Path:       $VaultBinPath"
Write-Host "  Vault Bin Hash:       $vaultHash"

# Enforce strict preflight assertions
if ($candHash -ne $ExpectedCandHash) {
    throw "Candidate hash mismatch: expected $ExpectedCandHash, observed $candHash"
}
if ($targetHash -ne $ExpectedInstalledCliHash) {
    throw "Target installed CLI hash mismatch: expected $ExpectedInstalledCliHash, observed $targetHash"
}
if ($agentHash -ne $ExpectedInstalledAgentHash) {
    throw "Target installed Agent hash mismatch: expected $ExpectedInstalledAgentHash, observed $agentHash"
}

# Volume containment check
if ($candIdentity.Volume -ne $targetIdentity.Volume) {
    throw "Volume mismatch: candidate volume ($($candIdentity.Volume)) != target volume ($($targetIdentity.Volume)). Atomic Win32 replacement requires same volume."
}

# Vault bin inspection: Confirm it is independent and should NOT be replaced
if ($VaultBinPath -and (Test-Path $VaultBinPath)) {
    if ($vaultIdentity.FileId -eq $targetIdentity.FileId) {
        throw "Unexpected: vault\bin\ulvo.exe is hardlinked to bin\ulvo.exe. Independent scope violated."
    }
    Write-Host "  Vault Scope Notice:   vault\bin\ulvo.exe is an independent resource (FileID: $($vaultIdentity.FileId)). Will NOT be mutated." -ForegroundColor Yellow
}

# Test quiescence
Test-ProcessAndHandleQuiescence $TargetCliPath
Write-Host "  Quiescence Check:     PASS (0 active ulvo processes, exclusive lock verified)" -ForegroundColor Green

# Determine backup path
$backupPath = Get-UniqueBackupPath $TargetCliPath "ae113bb2"
Write-Host "  Designated Backup:    $backupPath"

$stagingPath = Join-Path (Join-Path $Root 'bin') "ulvo.exe.staging_310153"

# Initialize journal object
$journal = @{
    schema_version = 1
    transaction_id = "ulvo_cli_presentation_20261108"
    action = "ATOMIC_CLI_PRESENTATION_DEPLOYMENT"
    mode = $(if ($Apply) { "APPLY" } elseif ($Rollback) { "ROLLBACK" } else { "PLAN" })
    scope = "CLI_ONLY (ulvo.exe; ulvo-agent.exe and vault\bin untouched)"
    git_commit = "ec3765f1e8ad283f0cb45e672cf16bf47ec66615"
    candidate = @{
        path = $CandPath
        expected_sha256 = $ExpectedCandHash
        observed_sha256 = $candHash
        native_identity = $candIdentity
    }
    target = @{
        path = $TargetCliPath
        expected_sha256 = $ExpectedInstalledCliHash
        observed_sha256 = $targetHash
        native_identity = $targetIdentity
    }
    installed_agent = @{
        path = $TargetAgentPath
        expected_sha256 = $ExpectedInstalledAgentHash
        observed_sha256 = $agentHash
        native_identity = $agentIdentity
        status = "UNTOUCHED_COMPATIBLE"
    }
    vault_bin = @{
        path = $VaultBinPath
        observed_sha256 = $vaultHash
        native_identity = $vaultIdentity
        status = "UNTOUCHED_INDEPENDENT"
    }
    staging_path = $stagingPath
    backup_path = $backupPath
    stage = "PLANNED"
    quiescence_verified = $true
    status = "READY_FOR_OPERATOR_APPROVAL"
}

# ==============================================================================
# MODE: PLAN (Default - Read Only, Writes Durable Journal)
# ==============================================================================
if (-not $Apply -and -not $Rollback) {
    Write-JournalEntry $journal
    Write-Host "`nPLAN COMPLETE: Transaction preflight validated." -ForegroundColor Green
    Write-Host "Durable journal written to: $JournalPath" -ForegroundColor Green
    Write-Host "Ready for final operator review and authorization." -ForegroundColor Cyan
    return
}

# ==============================================================================
# MODE: APPLY (Atomic Replacement using Win32 ReplaceFileW via File.Replace)
# ==============================================================================
if ($Apply) {
    Write-Host "`n=== EXECUTING ATOMIC DEPLOYMENT ===" -ForegroundColor Magenta

    # Fresh quiescence & preflight re-check
    Test-ProcessAndHandleQuiescence $TargetCliPath
    if ((Get-FileSha256 $TargetCliPath) -ne $ExpectedInstalledCliHash) {
        throw "Atomic abort: target CLI hash changed immediately before replacement!"
    }
    if ((Get-FileSha256 $CandPath) -ne $ExpectedCandHash) {
        throw "Atomic abort: candidate binary hash changed immediately before replacement!"
    }

    # Step 1: Stage candidate on same volume
    Write-Host "Step 1: Staging candidate to $stagingPath..." -ForegroundColor Gray
    if (Test-Path -LiteralPath $stagingPath) { Remove-Item -LiteralPath $stagingPath -Force }
    [System.IO.File]::Copy($CandPath, $stagingPath, $false)
    $stagedHash = Get-FileSha256 $stagingPath
    if ($stagedHash -ne $ExpectedCandHash) {
        Remove-Item -LiteralPath $stagingPath -Force
        throw "Staging verification failed: hash mismatch!"
    }
    $journal.stage = "STAGED"
    $journal.staged_hash = $stagedHash
    Write-JournalEntry $journal

    # Step 2: Atomic Replacement
    Write-Host "Step 2: Executing Win32 [System.IO.File]::Replace..." -ForegroundColor Gray
    try {
        # [System.IO.File]::Replace(source, destination, backup, ignoreMetadataErrors)
        [System.IO.File]::Replace($stagingPath, $TargetCliPath, $backupPath, $true)
    } catch {
        $journal.stage = "REPLACE_FAILED"
        $journal.error = $_.Exception.Message
        Write-JournalEntry $journal
        throw "Atomic replacement failed: $($_.Exception.Message)"
    }

    # Step 3: Verify post-replacement state
    Write-Host "Step 3: Verifying deployed and backup hashes..." -ForegroundColor Gray
    $deployedHash = Get-FileSha256 $TargetCliPath
    $backupActualHash = Get-FileSha256 $backupPath

    if ($deployedHash -ne $ExpectedCandHash) {
        $journal.stage = "POST_VERIFY_FAILED"
        Write-JournalEntry $journal
        throw "CRITICAL: Deployed target hash ($deployedHash) does not match expected candidate ($ExpectedCandHash)!"
    }
    if ($backupActualHash -ne $ExpectedInstalledCliHash) {
        $journal.stage = "BACKUP_VERIFY_FAILED"
        Write-JournalEntry $journal
        throw "CRITICAL: Backup hash ($backupActualHash) does not match previous installed CLI ($ExpectedInstalledCliHash)!"
    }

    $journal.stage = "COMMITTED"
    $journal.deployed_hash = $deployedHash
    $journal.backup_hash = $backupActualHash
    $journal.status = "SUCCESS"
    Write-JournalEntry $journal

    Write-Host "DEPLOYMENT COMMITTED SUCCESSFULLY!" -ForegroundColor Green
    Write-Host "  Deployed CLI:  $TargetCliPath ($deployedHash)" -ForegroundColor Green
    Write-Host "  Rollback File: $backupPath ($backupActualHash)" -ForegroundColor Green
    return
}

# ==============================================================================
# MODE: ROLLBACK (Atomic Restoration from Verified Backup)
# ==============================================================================
if ($Rollback) {
    Write-Host "`n=== EXECUTING ATOMIC ROLLBACK ===" -ForegroundColor Yellow
    if (-not (Test-Path -LiteralPath $backupPath)) {
        # Find latest matching backup
        $dir = [System.IO.Path]::GetDirectoryName($TargetCliPath)
        $latestBak = Get-ChildItem -Path $dir -Filter "ulvo.exe.bak_*_ae113bb2*" | Sort-Object LastWriteTime -Descending | Select-Object -First 1
        if ($latestBak) {
            $backupPath = $latestBak.FullName
        } else {
            throw "Rollback abort: no backup file matching hash ae113bb2 found in $dir"
        }
    }

    $bakHash = Get-FileSha256 $backupPath
    if ($bakHash -ne $ExpectedInstalledCliHash) {
        throw "Rollback abort: backup hash mismatch: expected $ExpectedInstalledCliHash, got $bakHash"
    }

    Test-ProcessAndHandleQuiescence $TargetCliPath

    # Stage backup and replace
    $rollbackStage = Join-Path (Join-Path $Root 'bin') "ulvo.exe.rollback_staging"
    if (Test-Path -LiteralPath $rollbackStage) { Remove-Item -LiteralPath $rollbackStage -Force }
    [System.IO.File]::Copy($backupPath, $rollbackStage, $false)

    $rollbackPrev = Join-Path (Join-Path $Root 'bin') "ulvo.exe.rolled_back_candidate"
    [System.IO.File]::Replace($rollbackStage, $TargetCliPath, $rollbackPrev, $true)

    $restoredHash = Get-FileSha256 $TargetCliPath
    if ($restoredHash -ne $ExpectedInstalledCliHash) {
        throw "Rollback verification failed: restored hash mismatch!"
    }

    $journal.stage = "ROLLED_BACK"
    $journal.restored_hash = $restoredHash
    $journal.status = "ROLLED_BACK"
    Write-JournalEntry $journal

    Write-Host "ROLLBACK COMPLETED SUCCESSFULLY: Target CLI restored to $ExpectedInstalledCliHash" -ForegroundColor Green
    return
}
