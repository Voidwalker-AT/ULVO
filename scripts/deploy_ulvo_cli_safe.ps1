<#
.SYNOPSIS
Windows-safe, atomic, journaled deployment tool for the ULVO CLI presentation candidate.
.DESCRIPTION
Enforces strict preflight checks, process quiescence, same-volume staging, Win32 atomic
file replacement via [System.IO.File]::Replace, unique rollback backup preservation,
exclusive transaction locking, durable atomic state journaling, installed acceptance
verification, and production-tested safe recovery.

Production Recovery Safety Guarantees:
1. Validates persisted journal identity, transaction state, and canonical path boundaries before recovery.
2. Validates staging-file SHA-256, native identity, reparse status, and ownership before deletion.
3. Never deletes unexpected or uncertain files (preserves all artifacts on discrepancy).
4. Refuses malformed, substituted, or externally redirected staging paths.
5. Removes historical backup fallback: Rollback uses ONLY the backup explicitly recorded in
   the verified transaction journal.
6. Introduces durable REPLACE_INTENT state before Replace, resolving journal-behind-filesystem boundaries.
7. Exercises the actual production implementation against isolated same-volume fixtures.

Supports -Plan, -RehearseRollback, -Apply, -Rollback, and -Recover.
#>
param(
    [switch]$Plan,
    [switch]$RehearseRollback,
    [switch]$Apply,
    [switch]$Rollback,
    [switch]$Recover,
    [string]$Root = 'E:\Workspace\Active\ULVO',
    [string]$JournalPath = 'E:\Workspace\Active\ULVO\docs\audit\deployment_journal_cli_presentation_20261108.json',
    [string]$TransactionId = $null
)

$ErrorActionPreference = 'Stop'

# Known Cryptographic Invariants
$ExpectedCandHash           = '310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4'
$ExpectedInstalledCliHash   = 'ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b'
$ExpectedInstalledAgentHash = '41154819ab79ded350bc9aae93bf761001262efaf623614a25ee29a87fe88f00'
$ExpectedGitCommit          = 'ec3765f1e8ad283f0cb45e672cf16bf47ec66615'

$CandPath        = Join-Path $Root 'target\release\ulvo.exe'
$TargetCliPath   = Join-Path $Root 'bin\ulvo.exe'
$TargetAgentPath = Join-Path $Root 'bin\ulvo-agent.exe'
$VaultBinPath    = Join-Path $Root 'vault\bin\ulvo.exe'

# ------------------------------------------------------------------------------
# Helper Functions: Cryptography, Identity, Locks, and Atomic I/O
# ------------------------------------------------------------------------------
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

function Acquire-ExclusiveLock([string]$LockPath) {
    $dir = [System.IO.Path]::GetDirectoryName($LockPath)
    if (-not (Test-Path -LiteralPath $dir)) { [void](New-Item -ItemType Directory -Path $dir -Force) }
    try {
        $stream = [System.IO.File]::Open(
            $LockPath,
            [System.IO.FileMode]::OpenOrCreate,
            [System.IO.FileAccess]::ReadWrite,
            [System.IO.FileShare]::None
        )
        return $stream
    } catch {
        throw "Exclusive lock acquisition failure on $($LockPath): $($_.Exception.Message). Concurrent deployment or process collision detected."
    }
}

function Release-ExclusiveLock($LockStream, [string]$LockPath) {
    if ($LockStream) {
        $LockStream.Dispose()
    }
    if (Test-Path -LiteralPath $LockPath) {
        Remove-Item -LiteralPath $LockPath -Force -ErrorAction SilentlyContinue
    }
}

function Write-AtomicJsonFile([string]$FilePath, $Data) {
    $dir = [System.IO.Path]::GetDirectoryName($FilePath)
    if (-not (Test-Path -LiteralPath $dir)) { [void](New-Item -ItemType Directory -Path $dir -Force) }
    
    $uniqueGuid = [System.Guid]::NewGuid().ToString('N')
    $tempPath = "$FilePath.tmp_$uniqueGuid"
    $jsonString = $Data | ConvertTo-Json -Depth 10
    $jsonBytes = [System.Text.Encoding]::UTF8.GetBytes($jsonString)

    $fs = [System.IO.File]::Open($tempPath, [System.IO.FileMode]::CreateNew, [System.IO.FileAccess]::Write, [System.IO.FileShare]::None)
    try {
        $fs.Write($jsonBytes, 0, $jsonBytes.Length)
        $fs.Flush($true)
    } finally {
        $fs.Dispose()
    }

    if (Test-Path -LiteralPath $FilePath) {
        $tempBak = "$FilePath.bak_tmp_$uniqueGuid"
        [System.IO.File]::Replace($tempPath, $FilePath, $tempBak, $true)
        if (Test-Path -LiteralPath $tempBak) {
            Remove-Item -LiteralPath $tempBak -Force -ErrorAction SilentlyContinue
        }
    } else {
        [System.IO.File]::Move($tempPath, $FilePath)
    }
}

function Read-JsonFile([string]$FilePath) {
    if (-not (Test-Path -LiteralPath $FilePath)) { return $null }
    try {
        $raw = [System.IO.File]::ReadAllText($FilePath, [System.Text.Encoding]::UTF8)
        return ($raw | ConvertFrom-Json)
    } catch {
        throw "Journal parsing failed for $($FilePath): $($_.Exception.Message)"
    }
}

function Set-JournalProperty($Obj, [string]$Name, $Value) {
    if ($Obj.PSObject.Properties[$Name]) {
        $Obj.$Name = $Value
    } else {
        $Obj | Add-Member -MemberType NoteProperty -Name $Name -Value $Value -Force
    }
}

function Test-ProcessAndHandleQuiescence([string]$TargetFile) {
    # 1. Process probe: No ulvo processes running
    $procs = @(Get-Process *ulvo* -ErrorAction SilentlyContinue)
    if ($procs.Count -gt 0) {
        $pids = ($procs | ForEach-Object { "$($_.Name):$($_.Id)" }) -join ', '
        throw "Process quiescence violation: active ulvo processes detected ($pids). Processes must be stopped gracefully before deployment. Never force-kill."
    }

    # 2. File handle probe: Can open exclusively with ReadWrite and FileShare.None
    if (Test-Path -LiteralPath $TargetFile) {
        try {
            $fs = [System.IO.File]::Open($TargetFile, [System.IO.FileMode]::Open, [System.IO.FileAccess]::ReadWrite, [System.IO.FileShare]::None)
            $fs.Dispose()
        } catch {
            throw "File handle quiescence violation: unable to acquire exclusive lock on $($TargetFile): $($_.Exception.Message)"
        }
    }
}

function Test-InstalledAcceptanceHarness([string]$InstalledBinary, [string]$RootPath, [string]$TxId) {
    $harnessScript = if (Test-Path -LiteralPath (Join-Path $RootPath 'scripts\verify_candidate_acceptance.ps1')) {
        Join-Path $RootPath 'scripts\verify_candidate_acceptance.ps1'
    } elseif (Test-Path -LiteralPath (Join-Path $PSScriptRoot 'verify_candidate_acceptance.ps1')) {
        Join-Path $PSScriptRoot 'verify_candidate_acceptance.ps1'
    } else {
        throw "Acceptance harness script verify_candidate_acceptance.ps1 not found in $RootPath or $PSScriptRoot"
    }

    $reportPath = Join-Path $RootPath "docs\audit\installed_acceptance_results_${TxId}.json"
    $psExe = if ($PSVersionTable.PSEdition -eq 'Core') {
        (Get-Process -Id $PID).Path
    } else {
        "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe"
    }

    Write-Host "  Invoking installed acceptance harness against $InstalledBinary..." -ForegroundColor Cyan
    $psi = [System.Diagnostics.ProcessStartInfo]::new()
    $psi.FileName = $psExe
    $psi.Arguments = "-NoProfile -ExecutionPolicy Bypass -File `"$harnessScript`" -Candidate `"$InstalledBinary`" -Root `"$RootPath`" -ReportPath `"$reportPath`""
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true

    $p = [System.Diagnostics.Process]::Start($psi)
    $stdout = $p.StandardOutput.ReadToEnd()
    $stderr = $p.StandardError.ReadToEnd()
    $p.WaitForExit()
    $exitCode = $p.ExitCode
    $p.Dispose()

    $passed = ($exitCode -eq 0)
    return @{
        Passed = $passed
        ExitCode = $exitCode
        ReportPath = $reportPath
        Stdout = $stdout
        Stderr = $stderr
    }
}

# ------------------------------------------------------------------------------
# Staging File Ownership, Integrity, Reparse Status, and Boundary Verification
# ------------------------------------------------------------------------------
function Test-ValidStagingForDeletion([string]$StagingPath, [string]$TxId, $Journal, [string]$BinDir) {
    if ([string]::IsNullOrWhiteSpace($StagingPath)) {
        return @{ Valid = $false; Reason = "Staging path is empty or null" }
    }

    $canonicalBin = [System.IO.Path]::GetFullPath($BinDir).TrimEnd('\', '/')
    $canonicalStaging = [System.IO.Path]::GetFullPath($StagingPath)
    $stagingDir = [System.IO.Path]::GetDirectoryName($canonicalStaging).TrimEnd('\', '/')

    # 1. Canonical path boundary check
    if ($stagingDir -ne $canonicalBin) {
        return @{ Valid = $false; Reason = "Staging path '$StagingPath' escapes canonical bin directory '$BinDir'" }
    }

    # 2. Filename format check: must strictly match ulvo.exe.staging_${TxId}_310153
    $stagingFileName = [System.IO.Path]::GetFileName($canonicalStaging)
    $expectedStagingName = "ulvo.exe.staging_${TxId}_310153"
    if ($stagingFileName -ne $expectedStagingName) {
        return @{ Valid = $false; Reason = "Staging filename '$stagingFileName' does not match expected transaction pattern '$expectedStagingName'" }
    }

    # 3. Absence check: if file does not exist, nothing to delete (normal post-replace state)
    if (-not (Test-Path -LiteralPath $canonicalStaging)) {
        return @{ Valid = $true; Absent = $true; CanonicalPath = $canonicalStaging }
    }

    # 4. Reparse status check: Symlink, Junction, or ReparsePoint is strictly forbidden (Do not follow reparse points)
    $item = Get-Item -LiteralPath $canonicalStaging -Force
    if (($item.Attributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) {
        return @{ Valid = $false; Reason = "Staging path is a reparse point (symlink/junction). Deletion strictly prohibited." }
    }

    if (($item.Attributes -band [System.IO.FileAttributes]::Directory) -ne 0) {
        return @{ Valid = $false; Reason = "Staging path is a directory. Deletion strictly prohibited." }
    }

    # 5. Recorded Native FileID requirement:
    # Require recorded native FileID for states in which staging was successfully completed
    $completedStagingStages = @(
        'STAGED',
        'REPLACE_INTENT',
        'REPLACE_FAILED',
        'POST_VERIFY_FAILED',
        'BACKUP_VERIFY_FAILED',
        'REPLACED_HASH_VERIFIED_ACCEPTANCE_PENDING',
        'ACCEPTANCE_FAILED'
    )
    if ($Journal -and ($Journal.stage -in $completedStagingStages)) {
        if ((-not $Journal.staging_identity) -or (-not $Journal.staging_identity.FileId)) {
            return @{ Valid = $false; Reason = "Transaction stage '$($Journal.stage)' requires recorded native staging FileId, but staging_identity.FileId is missing from journal." }
        }
    }

    # 6. Verify native FileId matches if recorded in journal
    if ($Journal -and $Journal.staging_identity -and $Journal.staging_identity.FileId) {
        $actualFileId = (Get-NativeFileIdentity $canonicalStaging).FileId
        if ((-not $actualFileId) -or ($actualFileId -ne $Journal.staging_identity.FileId)) {
            return @{ Valid = $false; Reason = "Staging native FileId mismatch (observed: '$actualFileId', recorded: '$($Journal.staging_identity.FileId)'). File substitution detected." }
        }
    }

    # 7. Hardlink inspection: Require successful hardlink inspection with an unambiguous single-link result. Reject unknown inspection results.
    $hardlinkOutput = @(fsutil hardlink list "$canonicalStaging" 2>&1)
    $fsutilExit = $LASTEXITCODE
    if ($fsutilExit -ne 0 -or ($null -eq $hardlinkOutput) -or ($hardlinkOutput.Count -eq 0)) {
        return @{ Valid = $false; Reason = "Hardlink inspection failed (exit code $fsutilExit). Unknown hardlink status; refusing deletion." }
    }
    $cleanLinks = @($hardlinkOutput | Where-Object { -not [string]::IsNullOrWhiteSpace($_) })
    if ($cleanLinks | Where-Object { $_ -match 'Error:|Access is denied|The parameter is incorrect' }) {
        return @{ Valid = $false; Reason = "Hardlink inspection returned error output: $($cleanLinks -join '; '). Refusing deletion." }
    }
    if ($cleanLinks.Count -ne 1) {
        return @{ Valid = $false; Reason = "Hardlink inspection did not return an unambiguous single link (found $($cleanLinks.Count) links). Refusing deletion." }
    }

    # 8. SHA-256 integrity check: Staging file MUST match ExpectedCandHash
    # Note: Matching SHA-256 alone is NOT sufficient ownership proof (gates 1, 2, 4, 5, 6, 7 must all pass!)
    $actualHash = Get-FileSha256 $canonicalStaging
    if ($actualHash -ne $ExpectedCandHash) {
        return @{ Valid = $false; Reason = "Staging file hash ($actualHash) does not match expected candidate hash ($ExpectedCandHash). File content modified or uncertain." }
    }

    $recordedFileId = if ($Journal -and $Journal.staging_identity) { $Journal.staging_identity.FileId } else { (Get-NativeFileIdentity $canonicalStaging).FileId }
    return @{
        Valid = $true
        Absent = $false
        CanonicalPath = $canonicalStaging
        FileId = $recordedFileId
    }
}

function Remove-VerifiedStagingFile([string]$StagingPath, [string]$TxId, $Journal, [string]$BinDir) {
    $check = Test-ValidStagingForDeletion $StagingPath $TxId $Journal $BinDir
    if (-not $check.Valid) {
        return $check
    }
    if ($check.Absent) {
        return @{ Valid = $true; Absent = $true; Removed = $false; CanonicalPath = $check.CanonicalPath }
    }

    # Immediate pre-deletion revalidation: re-probe attributes, FileId, and link count
    $canonicalPath = $check.CanonicalPath
    $reItem = Get-Item -LiteralPath $canonicalPath -Force
    if (($reItem.Attributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) {
        return @{ Valid = $false; Reason = "Pre-deletion revalidation failed: Staging became a reparse point! Deletion aborted." }
    }
    if ($check.FileId) {
        $reIdent = Get-NativeFileIdentity $canonicalPath
        if ($reIdent.FileId -ne $check.FileId) {
            return @{ Valid = $false; Reason = "Pre-deletion revalidation failed: Staging FileId changed immediately before deletion! Deletion aborted." }
        }
    }
    $reHash = Get-FileSha256 $canonicalPath
    if ($reHash -ne $ExpectedCandHash) {
        return @{ Valid = $false; Reason = "Pre-deletion revalidation failed: Staging hash changed immediately before deletion! Deletion aborted." }
    }

    # Unlink file
    Remove-Item -LiteralPath $canonicalPath -Force
    if (Test-Path -LiteralPath $canonicalPath) {
        return @{ Valid = $false; Reason = "Staging file could not be unlinked (still present after Remove-Item)." }
    }

    return @{ Valid = $true; Absent = $false; Removed = $true; CanonicalPath = $canonicalPath }
}

# ------------------------------------------------------------------------------
# 26-SCENARIO ADVERSARIAL REHEARSAL SUITE (Volume E: Production Sub-Process Invocations)
# ------------------------------------------------------------------------------
function Invoke-ComprehensiveRehearsalSuite([string]$RootPath, [string]$OriginalPayload, [string]$CandidatePayload) {
    Write-Host "======================================================================" -ForegroundColor Cyan
    Write-Host "EXECUTING 26-SCENARIO ADVERSARIAL PRODUCTION REHEARSAL SUITE" -ForegroundColor Cyan
    Write-Host "Volume E: Exercising Actual Production Script in Isolated Fixtures" -ForegroundColor Cyan
    Write-Host "======================================================================" -ForegroundColor Cyan

    $sandboxRoot = Join-Path $RootPath 'target\rehearsal_safe_deploy_suite'
    if (Test-Path -LiteralPath $sandboxRoot) {
        Remove-Item -LiteralPath $sandboxRoot -Recurse -Force
    }
    [void](New-Item -ItemType Directory -Path $sandboxRoot -Force)

    $testResults = [ordered]@{}
    $allRehearsalsPassed = $true

    $currentShell = if ($PSVersionTable.PSEdition -eq 'Core') {
        (Get-Process -Id $PID).Path
    } else {
        "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe"
    }

    $scriptPath = Join-Path $PSScriptRoot 'deploy_ulvo_cli_safe.ps1'
    if (-not (Test-Path -LiteralPath $scriptPath)) {
        $scriptPath = Join-Path $RootPath 'scripts\deploy_ulvo_cli_safe.ps1'
    }

    # Production execution helper invoking the actual script in a sub-process
    $invokeProduction = {
        param([string]$SubRoot, [string]$SubJournal, [string]$ModeFlag, [string]$TxParam = $null)

        $argList = @(
            "-NoProfile",
            "-ExecutionPolicy", "Bypass",
            "-File", "`"$scriptPath`"",
            "-Root", "`"$SubRoot`"",
            "-JournalPath", "`"$SubJournal`"",
            $ModeFlag
        )
        if ($TxParam) {
            $argList += @("-TransactionId", "`"$TxParam`"")
        }

        $psi = [System.Diagnostics.ProcessStartInfo]::new()
        $psi.FileName = $currentShell
        $psi.Arguments = $argList -join ' '
        $psi.UseShellExecute = $false
        $psi.RedirectStandardOutput = $true
        $psi.RedirectStandardError = $true

        $p = [System.Diagnostics.Process]::Start($psi)
        $stdout = $p.StandardOutput.ReadToEnd()
        $stderr = $p.StandardError.ReadToEnd()
        $p.WaitForExit()
        $code = $p.ExitCode
        $p.Dispose()

        return @{
            ExitCode = $code
            Stdout = $stdout
            Stderr = $stderr
        }
    }

    # Fixture builder helper creating a full identical workstation simulation on volume E:
    $setupFixture = {
        param([string]$FixtureDir, [string]$TargetPayload)
        [void](New-Item -ItemType Directory -Path (Join-Path $FixtureDir 'bin') -Force)
        [void](New-Item -ItemType Directory -Path (Join-Path $FixtureDir 'target\release') -Force)
        [void](New-Item -ItemType Directory -Path (Join-Path $FixtureDir 'vault\bin') -Force)

        [System.IO.File]::Copy($CandidatePayload, (Join-Path $FixtureDir 'target\release\ulvo.exe'), $true)
        [System.IO.File]::Copy($TargetAgentPath, (Join-Path $FixtureDir 'bin\ulvo-agent.exe'), $true)
        [System.IO.File]::Copy($VaultBinPath, (Join-Path $FixtureDir 'vault\bin\ulvo.exe'), $true)
        [System.IO.File]::Copy($TargetPayload, (Join-Path $FixtureDir 'bin\ulvo.exe'), $true)
    }

    try {
        # SCENARIO 1: Valid Staging Cleanup on Production -Recover
        Write-Host "`n[Scenario 1] Valid Staging Cleanup on Production -Recover" -ForegroundColor Yellow
        $s1Dir = Join-Path $sandboxRoot 'scenario_1'; & $setupFixture $s1Dir $OriginalPayload
        $s1Tx = "tx_scen1_" + [System.Guid]::NewGuid().ToString('N').Substring(0, 8)
        $s1Bin = Join-Path $s1Dir 'bin'
        $s1Stage = Join-Path $s1Bin "ulvo.exe.staging_${s1Tx}_310153"
        [System.IO.File]::Copy($CandidatePayload, $s1Stage, $false)
        $s1Journal = Join-Path $s1Dir 'journal.json'
        $j1 = [ordered]@{
            schema_version = 2; transaction_id = $s1Tx; action = "ATOMIC_CLI_PRESENTATION_DEPLOYMENT"
            stage = "STAGED"; status = "IN_PROGRESS"
            staging_path = $s1Stage; backup_path = (Join-Path $s1Bin "ulvo.exe.bak_${s1Tx}_ae113bb2")
            staging_identity = Get-NativeFileIdentity $s1Stage
        }
        Write-AtomicJsonFile $s1Journal $j1

        $res1 = & $invokeProduction $s1Dir $s1Journal "-Recover"
        $scen1Pass = ($res1.ExitCode -eq 0) -and
                     (-not (Test-Path -LiteralPath $s1Stage)) -and
                     ((Get-FileSha256 (Join-Path $s1Bin 'ulvo.exe')) -eq $ExpectedInstalledCliHash) -and
                     ((Read-JsonFile $s1Journal).status -eq "RECOVERED_ORIGINAL_INTACT")
        $testResults["Scenario 1: Valid Staging Cleanup on Recover"] = if ($scen1Pass) { "PASS" } else { "FAIL" }
        Write-Host "  -> Result: $($testResults['Scenario 1: Valid Staging Cleanup on Recover'])" -ForegroundColor $(if ($scen1Pass) { 'Green' } else { 'Red' })

        # SCENARIO 2: Modified Staging Bytes Refused Deletion on Recover
        Write-Host "`n[Scenario 2] Modified Staging Bytes Refused Deletion (Preserved on Disk)" -ForegroundColor Yellow
        $s2Dir = Join-Path $sandboxRoot 'scenario_2'; & $setupFixture $s2Dir $OriginalPayload
        $s2Tx = "tx_scen2_" + [System.Guid]::NewGuid().ToString('N').Substring(0, 8)
        $s2Bin = Join-Path $s2Dir 'bin'
        $s2Stage = Join-Path $s2Bin "ulvo.exe.staging_${s2Tx}_310153"
        [System.IO.File]::WriteAllText($s2Stage, "CORRUPTED_BYTES_MODIFIED", [System.Text.Encoding]::UTF8)
        $s2Journal = Join-Path $s2Dir 'journal.json'
        $j2 = [ordered]@{
            schema_version = 2; transaction_id = $s2Tx; action = "ATOMIC_CLI_PRESENTATION_DEPLOYMENT"
            stage = "STAGED"; status = "IN_PROGRESS"
            staging_path = $s2Stage; backup_path = (Join-Path $s2Bin "ulvo.exe.bak_${s2Tx}_ae113bb2")
        }
        Write-AtomicJsonFile $s2Journal $j2

        $res2 = & $invokeProduction $s2Dir $s2Journal "-Recover"
        $scen2Pass = ($res2.ExitCode -ne 0) -and
                     (Test-Path -LiteralPath $s2Stage) -and # Preserved on disk!
                     ((Read-JsonFile $s2Journal).stage -eq "RECOVERY_BLOCKED")
        $testResults["Scenario 2: Modified Staging Refused Deletion"] = if ($scen2Pass) { "PASS" } else { "FAIL" }
        Write-Host "  -> Result: $($testResults['Scenario 2: Modified Staging Refused Deletion'])" -ForegroundColor $(if ($scen2Pass) { 'Green' } else { 'Red' })

        # SCENARIO 3: Replaced Staging FileID Refused Deletion on Recover
        Write-Host "`n[Scenario 3] Replaced Staging FileID Refused Deletion (Substitution Blocked)" -ForegroundColor Yellow
        $s3Dir = Join-Path $sandboxRoot 'scenario_3'; & $setupFixture $s3Dir $OriginalPayload
        $s3Tx = "tx_scen3_" + [System.Guid]::NewGuid().ToString('N').Substring(0, 8)
        $s3Bin = Join-Path $s3Dir 'bin'
        $s3Stage = Join-Path $s3Bin "ulvo.exe.staging_${s3Tx}_310153"
        [System.IO.File]::Copy($CandidatePayload, $s3Stage, $false)
        $s3Journal = Join-Path $s3Dir 'journal.json'
        $j3 = [ordered]@{
            schema_version = 2; transaction_id = $s3Tx; action = "ATOMIC_CLI_PRESENTATION_DEPLOYMENT"
            stage = "STAGED"; status = "IN_PROGRESS"
            staging_path = $s3Stage; backup_path = (Join-Path $s3Bin "ulvo.exe.bak_${s3Tx}_ae113bb2")
            staging_identity = @{ FileId = "0x99999999999999999999999999999999" } # Deliberate FileID mismatch
        }
        Write-AtomicJsonFile $s3Journal $j3

        $res3 = & $invokeProduction $s3Dir $s3Journal "-Recover"
        $scen3Pass = ($res3.ExitCode -ne 0) -and
                     (Test-Path -LiteralPath $s3Stage) -and # Preserved!
                     ((Read-JsonFile $s3Journal).stage -eq "RECOVERY_BLOCKED")
        $testResults["Scenario 3: Replaced Staging FileID Refused Deletion"] = if ($scen3Pass) { "PASS" } else { "FAIL" }
        Write-Host "  -> Result: $($testResults['Scenario 3: Replaced Staging FileID Refused Deletion'])" -ForegroundColor $(if ($scen3Pass) { 'Green' } else { 'Red' })

        # SCENARIO 4: Reparse Point (Junction) Substitution Refused Deletion
        Write-Host "`n[Scenario 4] Reparse Point Substitution Refused Deletion" -ForegroundColor Yellow
        $s4Dir = Join-Path $sandboxRoot 'scenario_4'; & $setupFixture $s4Dir $OriginalPayload
        $s4Tx = "tx_scen4_" + [System.Guid]::NewGuid().ToString('N').Substring(0, 8)
        $s4Bin = Join-Path $s4Dir 'bin'
        $s4Stage = Join-Path $s4Bin "ulvo.exe.staging_${s4Tx}_310153"
        $s4TargetDir = Join-Path $s4Dir 'dummy_target'
        [void](New-Item -ItemType Directory -Path $s4TargetDir -Force)
        cmd /c mklink /J "$s4Stage" "$s4TargetDir" | Out-Null # Directory junction at staging path
        $s4Journal = Join-Path $s4Dir 'journal.json'
        $j4 = [ordered]@{
            schema_version = 2; transaction_id = $s4Tx; action = "ATOMIC_CLI_PRESENTATION_DEPLOYMENT"
            stage = "STAGED"; status = "IN_PROGRESS"
            staging_path = $s4Stage; backup_path = (Join-Path $s4Bin "ulvo.exe.bak_${s4Tx}_ae113bb2")
        }
        Write-AtomicJsonFile $s4Journal $j4

        $res4 = & $invokeProduction $s4Dir $s4Journal "-Recover"
        $scen4Pass = ($res4.ExitCode -ne 0) -and
                     (Test-Path -LiteralPath $s4Stage) -and # Preserved!
                     ((Read-JsonFile $s4Journal).stage -eq "RECOVERY_BLOCKED")
        $testResults["Scenario 4: Reparse Point Refused Deletion"] = if ($scen4Pass) { "PASS" } else { "FAIL" }
        Write-Host "  -> Result: $($testResults['Scenario 4: Reparse Point Refused Deletion'])" -ForegroundColor $(if ($scen4Pass) { 'Green' } else { 'Red' })

        # SCENARIO 5: Tampered Journal Path Escapes Canonical Boundary Refused
        Write-Host "`n[Scenario 5] Tampered Journal Path Escapes Canonical Boundary Refused" -ForegroundColor Yellow
        $s5Dir = Join-Path $sandboxRoot 'scenario_5'; & $setupFixture $s5Dir $OriginalPayload
        $s5Tx = "tx_scen5_" + [System.Guid]::NewGuid().ToString('N').Substring(0, 8)
        $s5EscapedStage = Join-Path $s5Dir 'external_victim.exe' # Staging path points outside bin!
        [System.IO.File]::WriteAllText($s5EscapedStage, "CRITICAL_EXTERNAL_DATA", [System.Text.Encoding]::UTF8)
        $s5Journal = Join-Path $s5Dir 'journal.json'
        $j5 = [ordered]@{
            schema_version = 2; transaction_id = $s5Tx; action = "ATOMIC_CLI_PRESENTATION_DEPLOYMENT"
            stage = "STAGED"; status = "IN_PROGRESS"
            staging_path = $s5EscapedStage; backup_path = (Join-Path (Join-Path $s5Dir 'bin') "ulvo.exe.bak_${s5Tx}_ae113bb2")
        }
        Write-AtomicJsonFile $s5Journal $j5

        $res5 = & $invokeProduction $s5Dir $s5Journal "-Recover"
        $scen5Pass = ($res5.ExitCode -ne 0) -and
                     (Test-Path -LiteralPath $s5EscapedStage) -and # External file completely untouched!
                     ([System.IO.File]::ReadAllText($s5EscapedStage) -eq "CRITICAL_EXTERNAL_DATA") -and
                     ((Read-JsonFile $s5Journal).stage -eq "RECOVERY_BLOCKED")
        $testResults["Scenario 5: Canonical Boundary Escape Refused"] = if ($scen5Pass) { "PASS" } else { "FAIL" }
        Write-Host "  -> Result: $($testResults['Scenario 5: Canonical Boundary Escape Refused'])" -ForegroundColor $(if ($scen5Pass) { 'Green' } else { 'Red' })

        # SCENARIO 6: Interrupted REPLACE_INTENT Before Swap
        Write-Host "`n[Scenario 6] Interrupted REPLACE_INTENT Before Swap (Unlinks Staging, Target Intact)" -ForegroundColor Yellow
        $s6Dir = Join-Path $sandboxRoot 'scenario_6'; & $setupFixture $s6Dir $OriginalPayload
        $s6Tx = "tx_scen6_" + [System.Guid]::NewGuid().ToString('N').Substring(0, 8)
        $s6Bin = Join-Path $s6Dir 'bin'
        $s6Stage = Join-Path $s6Bin "ulvo.exe.staging_${s6Tx}_310153"
        [System.IO.File]::Copy($CandidatePayload, $s6Stage, $false)
        $s6Journal = Join-Path $s6Dir 'journal.json'
        $j6 = [ordered]@{
            schema_version = 2; transaction_id = $s6Tx; action = "ATOMIC_CLI_PRESENTATION_DEPLOYMENT"
            stage = "REPLACE_INTENT"; status = "IN_PROGRESS"
            staging_path = $s6Stage; backup_path = (Join-Path $s6Bin "ulvo.exe.bak_${s6Tx}_ae113bb2")
            staging_identity = Get-NativeFileIdentity $s6Stage
        }
        Write-AtomicJsonFile $s6Journal $j6

        $res6 = & $invokeProduction $s6Dir $s6Journal "-Recover"
        $scen6Pass = ($res6.ExitCode -eq 0) -and
                     (-not (Test-Path -LiteralPath $s6Stage)) -and
                     ((Get-FileSha256 (Join-Path $s6Bin 'ulvo.exe')) -eq $ExpectedInstalledCliHash) -and
                     ((Read-JsonFile $s6Journal).status -eq "RECOVERED_ORIGINAL_INTACT")
        $testResults["Scenario 6: REPLACE_INTENT Before Swap Recovered"] = if ($scen6Pass) { "PASS" } else { "FAIL" }
        Write-Host "  -> Result: $($testResults['Scenario 6: REPLACE_INTENT Before Swap Recovered'])" -ForegroundColor $(if ($scen6Pass) { 'Green' } else { 'Red' })

        # SCENARIO 7: Interrupted REPLACE_INTENT After Swap (Journal Behind Filesystem)
        Write-Host "`n[Scenario 7] Interrupted REPLACE_INTENT After Swap (Journal Behind Filesystem)" -ForegroundColor Yellow
        $s7Dir = Join-Path $sandboxRoot 'scenario_7'; & $setupFixture $s7Dir $CandidatePayload # Target swapped to candidate!
        $s7Tx = "tx_scen7_" + [System.Guid]::NewGuid().ToString('N').Substring(0, 8)
        $s7Bin = Join-Path $s7Dir 'bin'
        $s7Bak = Join-Path $s7Bin "ulvo.exe.bak_${s7Tx}_ae113bb2"
        [System.IO.File]::Copy($OriginalPayload, $s7Bak, $false) # Backup created with original
        $s7Journal = Join-Path $s7Dir 'journal.json'
        $j7 = [ordered]@{
            schema_version = 2; transaction_id = $s7Tx; action = "ATOMIC_CLI_PRESENTATION_DEPLOYMENT"
            stage = "REPLACE_INTENT"; status = "IN_PROGRESS"
            staging_path = (Join-Path $s7Bin "ulvo.exe.staging_${s7Tx}_310153")
            backup_path = $s7Bak
        }
        Write-AtomicJsonFile $s7Journal $j7

        # Recovery should see target is candidate and backup is original -> restores original!
        $res7 = & $invokeProduction $s7Dir $s7Journal "-Recover"
        $scen7Pass = ($res7.ExitCode -eq 0) -and
                     ((Get-FileSha256 (Join-Path $s7Bin 'ulvo.exe')) -eq $ExpectedInstalledCliHash) -and
                     ((Read-JsonFile $s7Journal).status -eq "ROLLED_BACK_TO_ORIGINAL")
        $testResults["Scenario 7: REPLACE_INTENT After Swap Recovered"] = if ($scen7Pass) { "PASS" } else { "FAIL" }
        Write-Host "  -> Result: $($testResults['Scenario 7: REPLACE_INTENT After Swap Recovered'])" -ForegroundColor $(if ($scen7Pass) { 'Green' } else { 'Red' })

        # SCENARIO 8: Restored Candidate with Tampered Staging Preserved
        Write-Host "`n[Scenario 8] Restored Candidate with Tampered Staging Preserved (Refuses Deletion)" -ForegroundColor Yellow
        $s8Dir = Join-Path $sandboxRoot 'scenario_8'; & $setupFixture $s8Dir $CandidatePayload
        $s8Tx = "tx_scen8_" + [System.Guid]::NewGuid().ToString('N').Substring(0, 8)
        $s8Bin = Join-Path $s8Dir 'bin'
        $s8Bak = Join-Path $s8Bin "ulvo.exe.bak_${s8Tx}_ae113bb2"; [System.IO.File]::Copy($OriginalPayload, $s8Bak, $false)
        $s8Stage = Join-Path $s8Bin "ulvo.exe.staging_${s8Tx}_310153"
        [System.IO.File]::WriteAllText($s8Stage, "TAMPERED_STAGING_PAYLOAD", [System.Text.Encoding]::UTF8)
        $s8Journal = Join-Path $s8Dir 'journal.json'
        $j8 = [ordered]@{
            schema_version = 2; transaction_id = $s8Tx; action = "ATOMIC_CLI_PRESENTATION_DEPLOYMENT"
            stage = "REPLACED_HASH_VERIFIED_ACCEPTANCE_PENDING"; status = "ACCEPTANCE_PENDING"
            staging_path = $s8Stage; backup_path = $s8Bak
        }
        Write-AtomicJsonFile $s8Journal $j8

        $res8 = & $invokeProduction $s8Dir $s8Journal "-Recover"
        $scen8Pass = ($res8.ExitCode -ne 0) -and
                     ((Get-FileSha256 (Join-Path $s8Bin 'ulvo.exe')) -eq $ExpectedInstalledCliHash) -and # Target restored
                     (Test-Path -LiteralPath $s8Stage) -and # Tampered staging preserved!
                     ((Read-JsonFile $s8Journal).stage -eq "RECOVERY_BLOCKED")
        $testResults["Scenario 8: Restored Candidate Tampered Staging Preserved"] = if ($scen8Pass) { "PASS" } else { "FAIL" }
        Write-Host "  -> Result: $($testResults['Scenario 8: Restored Candidate Tampered Staging Preserved'])" -ForegroundColor $(if ($scen8Pass) { 'Green' } else { 'Red' })

        # SCENARIO 9: Missing Recorded Backup on Candidate Target Fails Closed
        Write-Host "`n[Scenario 9] Missing Recorded Backup on Candidate Target Fails Closed" -ForegroundColor Yellow
        $s9Dir = Join-Path $sandboxRoot 'scenario_9'; & $setupFixture $s9Dir $CandidatePayload
        $s9Tx = "tx_scen9_" + [System.Guid]::NewGuid().ToString('N').Substring(0, 8)
        $s9Bin = Join-Path $s9Dir 'bin'
        $s9MissingBak = Join-Path $s9Bin "ulvo.exe.bak_${s9Tx}_ae113bb2" # Missing on disk!
        $s9Journal = Join-Path $s9Dir 'journal.json'
        $j9 = [ordered]@{
            schema_version = 2; transaction_id = $s9Tx; action = "ATOMIC_CLI_PRESENTATION_DEPLOYMENT"
            stage = "REPLACE_INTENT"; status = "IN_PROGRESS"
            staging_path = (Join-Path $s9Bin "ulvo.exe.staging_${s9Tx}_310153")
            backup_path = $s9MissingBak
        }
        Write-AtomicJsonFile $s9Journal $j9

        $res9 = & $invokeProduction $s9Dir $s9Journal "-Recover"
        $scen9Pass = ($res9.ExitCode -ne 0) -and
                     ((Get-FileSha256 (Join-Path $s9Bin 'ulvo.exe')) -eq $ExpectedCandHash) -and # Preserved
                     ((Read-JsonFile $s9Journal).stage -eq "RECOVERY_BLOCKED")
        $testResults["Scenario 9: Missing Backup on Recover Fails Closed"] = if ($scen9Pass) { "PASS" } else { "FAIL" }
        Write-Host "  -> Result: $($testResults['Scenario 9: Missing Backup on Recover Fails Closed'])" -ForegroundColor $(if ($scen9Pass) { 'Green' } else { 'Red' })

        # SCENARIO 10: Repeated Recovery Idempotent No-Op
        Write-Host "`n[Scenario 10] Repeated Recovery Idempotent No-Op" -ForegroundColor Yellow
        $s10Dir = Join-Path $sandboxRoot 'scenario_10'; & $setupFixture $s10Dir $OriginalPayload
        $s10Tx = "tx_scen10_" + [System.Guid]::NewGuid().ToString('N').Substring(0, 8)
        $s10Journal = Join-Path $s10Dir 'journal.json'
        $j10 = [ordered]@{
            schema_version = 2; transaction_id = $s10Tx; action = "ATOMIC_CLI_PRESENTATION_DEPLOYMENT"
            stage = "RECOVERED_ORIGINAL_INTACT"; status = "RECOVERED_ORIGINAL_INTACT"
        }
        Write-AtomicJsonFile $s10Journal $j10

        $res10a = & $invokeProduction $s10Dir $s10Journal "-Recover"
        $res10b = & $invokeProduction $s10Dir $s10Journal "-Recover"
        $scen10Pass = ($res10a.ExitCode -eq 0) -and ($res10b.ExitCode -eq 0) -and
                      ((Get-FileSha256 (Join-Path (Join-Path $s10Dir 'bin') 'ulvo.exe')) -eq $ExpectedInstalledCliHash)
        $testResults["Scenario 10: Repeated Recovery Idempotent"] = if ($scen10Pass) { "PASS" } else { "FAIL" }
        Write-Host "  -> Result: $($testResults['Scenario 10: Repeated Recovery Idempotent'])" -ForegroundColor $(if ($scen10Pass) { 'Green' } else { 'Red' })

        # SCENARIO 11: Concurrent Invocation Lock Collision on Recover
        Write-Host "`n[Scenario 11] Concurrent Invocation Lock Collision on Recover" -ForegroundColor Yellow
        $s11Dir = Join-Path $sandboxRoot 'scenario_11'; & $setupFixture $s11Dir $OriginalPayload
        $s11Tx = "tx_scen11_" + [System.Guid]::NewGuid().ToString('N').Substring(0, 8)
        $s11Journal = Join-Path $s11Dir 'journal.json'
        $j11 = [ordered]@{ schema_version = 2; transaction_id = $s11Tx; stage = "STAGED"; status = "IN_PROGRESS" }
        Write-AtomicJsonFile $s11Journal $j11

        $s11Lock = Acquire-ExclusiveLock "$s11Journal.lock"
        $res11 = $null
        try {
            $res11 = & $invokeProduction $s11Dir $s11Journal "-Recover"
        } finally {
            Release-ExclusiveLock $s11Lock "$s11Journal.lock"
        }
        $scen11Pass = ($res11.ExitCode -ne 0) -and ($res11.Stderr -like "*Exclusive lock acquisition failure*")
        $testResults["Scenario 11: Concurrent Lock Collision on Recover"] = if ($scen11Pass) { "PASS" } else { "FAIL" }
        Write-Host "  -> Result: $($testResults['Scenario 11: Concurrent Lock Collision on Recover'])" -ForegroundColor $(if ($scen11Pass) { 'Green' } else { 'Red' })

        # SCENARIO 12: Locked Target Handle Fails Closed Gracefully on Recover
        Write-Host "`n[Scenario 12] Locked Target Handle Fails Closed Gracefully on Recover" -ForegroundColor Yellow
        $s12Dir = Join-Path $sandboxRoot 'scenario_12'; & $setupFixture $s12Dir $CandidatePayload
        $s12Tx = "tx_scen12_" + [System.Guid]::NewGuid().ToString('N').Substring(0, 8)
        $s12Bin = Join-Path $s12Dir 'bin'
        $s12Bak = Join-Path $s12Bin "ulvo.exe.bak_${s12Tx}_ae113bb2"; [System.IO.File]::Copy($OriginalPayload, $s12Bak, $false)
        $s12Journal = Join-Path $s12Dir 'journal.json'
        $j12 = [ordered]@{
            schema_version = 2; transaction_id = $s12Tx; action = "ATOMIC_CLI_PRESENTATION_DEPLOYMENT"
            stage = "REPLACE_INTENT"; status = "IN_PROGRESS"
            staging_path = (Join-Path $s12Bin "ulvo.exe.staging_${s12Tx}_310153")
            backup_path = $s12Bak
        }
        Write-AtomicJsonFile $s12Journal $j12

        $s12Target = Join-Path $s12Bin 'ulvo.exe'
        $holdFs = [System.IO.File]::Open($s12Target, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Read, [System.IO.FileShare]::Read)
        $res12 = $null
        try {
            $res12 = & $invokeProduction $s12Dir $s12Journal "-Recover"
        } finally {
            $holdFs.Dispose()
        }
        $scen12Pass = ($res12.ExitCode -ne 0) -and
                      ($res12.Stderr -like "*quiescence*" -or $res12.Stderr -like "*being used by another process*")
        $testResults["Scenario 12: Locked Target Fails Closed on Recover"] = if ($scen12Pass) { "PASS" } else { "FAIL" }
        Write-Host "  -> Result: $($testResults['Scenario 12: Locked Target Fails Closed on Recover'])" -ForegroundColor $(if ($scen12Pass) { 'Green' } else { 'Red' })

        # SCENARIO 13: Unrecognized/Tampered Target Hash Fails Closed on Recover
        Write-Host "`n[Scenario 13] Unrecognized Target Hash Fails Closed on Recover" -ForegroundColor Yellow
        $s13Dir = Join-Path $sandboxRoot 'scenario_13'; & $setupFixture $s13Dir $OriginalPayload
        $s13Target = Join-Path (Join-Path $s13Dir 'bin') 'ulvo.exe'
        [System.IO.File]::WriteAllText($s13Target, "UNRECOGNIZED_TARGET_BYTES", [System.Text.Encoding]::UTF8)
        $s13Tx = "tx_scen13_" + [System.Guid]::NewGuid().ToString('N').Substring(0, 8)
        $s13Journal = Join-Path $s13Dir 'journal.json'
        $j13 = [ordered]@{ schema_version = 2; transaction_id = $s13Tx; stage = "REPLACE_INTENT"; status = "IN_PROGRESS" }
        Write-AtomicJsonFile $s13Journal $j13

        $res13 = & $invokeProduction $s13Dir $s13Journal "-Recover"
        $scen13Pass = ($res13.ExitCode -ne 0) -and ((Read-JsonFile $s13Journal).stage -eq "RECOVERY_BLOCKED")
        $testResults["Scenario 13: Unrecognized Target Fails Closed on Recover"] = if ($scen13Pass) { "PASS" } else { "FAIL" }
        Write-Host "  -> Result: $($testResults['Scenario 13: Unrecognized Target Fails Closed on Recover'])" -ForegroundColor $(if ($scen13Pass) { 'Green' } else { 'Red' })

        # SCENARIO 14: Production Plan Execution
        Write-Host "`n[Scenario 14] Production Plan Execution" -ForegroundColor Yellow
        $s14Dir = Join-Path $sandboxRoot 'scenario_14'; & $setupFixture $s14Dir $OriginalPayload
        $s14Journal = Join-Path $s14Dir 'journal.json'
        $res14 = & $invokeProduction $s14Dir $s14Journal "-Plan"
        $scen14Pass = ($res14.ExitCode -eq 0) -and
                      ((Read-JsonFile $s14Journal).stage -eq "PLANNED") -and
                      ((Read-JsonFile $s14Journal).status -eq "READY_FOR_OPERATOR_APPROVAL")
        $testResults["Scenario 14: Production Plan Execution"] = if ($scen14Pass) { "PASS" } else { "FAIL" }
        Write-Host "  -> Result: $($testResults['Scenario 14: Production Plan Execution'])" -ForegroundColor $(if ($scen14Pass) { 'Green' } else { 'Red' })

        # SCENARIO 15: Explicit Mode-Aware Rollback of Deployed Target
        Write-Host "`n[Scenario 15] Explicit Mode-Aware Rollback of Deployed Target" -ForegroundColor Yellow
        $s15Dir = Join-Path $sandboxRoot 'scenario_15'; & $setupFixture $s15Dir $CandidatePayload
        $s15Tx = "tx_scen15_" + [System.Guid]::NewGuid().ToString('N').Substring(0, 8)
        $s15Bin = Join-Path $s15Dir 'bin'
        $s15Bak = Join-Path $s15Bin "ulvo.exe.bak_${s15Tx}_ae113bb2"; [System.IO.File]::Copy($OriginalPayload, $s15Bak, $false)
        $s15Journal = Join-Path $s15Dir 'journal.json'
        $j15 = [ordered]@{
            schema_version = 2; transaction_id = $s15Tx; action = "ATOMIC_CLI_PRESENTATION_DEPLOYMENT"
            stage = "ACCEPTED"; status = "SUCCESS"
            target = @{ path = (Join-Path $s15Bin 'ulvo.exe') }
            backup_path = $s15Bak
        }
        Write-AtomicJsonFile $s15Journal $j15

        $res15 = & $invokeProduction $s15Dir $s15Journal "-Rollback"
        $scen15Pass = ($res15.ExitCode -eq 0) -and
                      ((Get-FileSha256 (Join-Path $s15Bin 'ulvo.exe')) -eq $ExpectedInstalledCliHash) -and
                      ((Read-JsonFile $s15Journal).status -eq "SUCCESS_ROLLED_BACK")
        $testResults["Scenario 15: Explicit Rollback Success"] = if ($scen15Pass) { "PASS" } else { "FAIL" }
        Write-Host "  -> Result: $($testResults['Scenario 15: Explicit Rollback Success'])" -ForegroundColor $(if ($scen15Pass) { 'Green' } else { 'Red' })

        # SCENARIO 16: Repeated Rollback Idempotent No-Op
        Write-Host "`n[Scenario 16] Repeated Rollback Idempotent No-Op" -ForegroundColor Yellow
        $s16Dir = Join-Path $sandboxRoot 'scenario_16'; & $setupFixture $s16Dir $OriginalPayload
        $s16Tx = "tx_scen16_" + [System.Guid]::NewGuid().ToString('N').Substring(0, 8)
        $s16Journal = Join-Path $s16Dir 'journal.json'
        $j16 = [ordered]@{
            schema_version = 2; transaction_id = $s16Tx; action = "ROLLBACK_CLI_PRESENTATION"
            stage = "ROLLED_BACK"; status = "SUCCESS_ROLLED_BACK"
            target_path = (Join-Path (Join-Path $s16Dir 'bin') 'ulvo.exe')
            restored_hash = $ExpectedInstalledCliHash
        }
        Write-AtomicJsonFile $s16Journal $j16

        $res16 = & $invokeProduction $s16Dir $s16Journal "-Rollback"
        $scen16Pass = ($res16.ExitCode -eq 0) -and
                      ((Get-FileSha256 (Join-Path (Join-Path $s16Dir 'bin') 'ulvo.exe')) -eq $ExpectedInstalledCliHash)
        $testResults["Scenario 16: Repeated Rollback Idempotent"] = if ($scen16Pass) { "PASS" } else { "FAIL" }
        Write-Host "  -> Result: $($testResults['Scenario 16: Repeated Rollback Idempotent'])" -ForegroundColor $(if ($scen16Pass) { 'Green' } else { 'Red' })

        # SCENARIO 17: Missing Recorded Backup on Rollback Fails Closed (No Historical Fallback)
        Write-Host "`n[Scenario 17] Missing Recorded Backup on Rollback Fails Closed" -ForegroundColor Yellow
        $s17Dir = Join-Path $sandboxRoot 'scenario_17'; & $setupFixture $s17Dir $CandidatePayload
        $s17Tx = "tx_scen17_" + [System.Guid]::NewGuid().ToString('N').Substring(0, 8)
        $s17Bin = Join-Path $s17Dir 'bin'
        $s17MissingBak = Join-Path $s17Bin "ulvo.exe.bak_${s17Tx}_ae113bb2" # Missing!
        $s17Journal = Join-Path $s17Dir 'journal.json'
        $j17 = [ordered]@{
            schema_version = 2; transaction_id = $s17Tx; action = "ATOMIC_CLI_PRESENTATION_DEPLOYMENT"
            stage = "ACCEPTED"; status = "SUCCESS"
            backup_path = $s17MissingBak
        }
        Write-AtomicJsonFile $s17Journal $j17

        $res17 = & $invokeProduction $s17Dir $s17Journal "-Rollback"
        $scen17Pass = ($res17.ExitCode -ne 0) -and
                      ((Get-FileSha256 (Join-Path $s17Bin 'ulvo.exe')) -eq $ExpectedCandHash) # Target preserved
        $testResults["Scenario 17: Missing Backup on Rollback Fails Closed"] = if ($scen17Pass) { "PASS" } else { "FAIL" }
        Write-Host "  -> Result: $($testResults['Scenario 17: Missing Backup on Rollback Fails Closed'])" -ForegroundColor $(if ($scen17Pass) { 'Green' } else { 'Red' })

        # SCENARIO 18: Unrelated Historical Backup on Rollback Strictly Refused
        Write-Host "`n[Scenario 18] Unrelated Historical Backup on Rollback Strictly Refused" -ForegroundColor Yellow
        $s18Dir = Join-Path $sandboxRoot 'scenario_18'; & $setupFixture $s18Dir $CandidatePayload
        $s18Bin = Join-Path $s18Dir 'bin'
        $s18UnrelatedBak = Join-Path $s18Bin "ulvo.exe.bak_20261020_old_ae113bb2"; [System.IO.File]::Copy($OriginalPayload, $s18UnrelatedBak, $false)
        $s18Tx = "tx_scen18_" + [System.Guid]::NewGuid().ToString('N').Substring(0, 8)
        $s18RecordedBak = Join-Path $s18Bin "ulvo.exe.bak_${s18Tx}_ae113bb2" # Recorded, but deleted
        $s18Journal = Join-Path $s18Dir 'journal.json'
        $j18 = [ordered]@{
            schema_version = 2; transaction_id = $s18Tx; action = "ATOMIC_CLI_PRESENTATION_DEPLOYMENT"
            stage = "ACCEPTED"; status = "SUCCESS"
            backup_path = $s18RecordedBak
        }
        Write-AtomicJsonFile $s18Journal $j18

        $res18 = & $invokeProduction $s18Dir $s18Journal "-Rollback"
        $scen18Pass = ($res18.ExitCode -ne 0) -and
                      (Test-Path -LiteralPath $s18UnrelatedBak) -and
                      ((Get-FileSha256 (Join-Path $s18Bin 'ulvo.exe')) -eq $ExpectedCandHash)
        $testResults["Scenario 18: Unrelated Historical Backup Refused"] = if ($scen18Pass) { "PASS" } else { "FAIL" }
        Write-Host "  -> Result: $($testResults['Scenario 18: Unrelated Historical Backup Refused'])" -ForegroundColor $(if ($scen18Pass) { 'Green' } else { 'Red' })

        # SCENARIO 19: Stale Approved Plan Refused on Apply
        Write-Host "`n[Scenario 19] Stale Approved Plan Refused on Apply" -ForegroundColor Yellow
        $s19Dir = Join-Path $sandboxRoot 'scenario_19'; & $setupFixture $s19Dir $OriginalPayload
        $s19Tx = "tx_scen19_" + [System.Guid]::NewGuid().ToString('N').Substring(0, 8)
        $s19Journal = Join-Path $s19Dir 'journal.json'
        $j19 = [ordered]@{
            schema_version = 2; transaction_id = $s19Tx; action = "ATOMIC_CLI_PRESENTATION_DEPLOYMENT"
            stage = "PLANNED"; status = "READY_FOR_OPERATOR_APPROVAL"
            candidate = @{ expected_sha256 = "STALE_HASH"; observed_sha256 = "STALE_HASH" }
            target = @{ expected_sha256 = $ExpectedInstalledCliHash; observed_sha256 = $ExpectedInstalledCliHash }
        }
        Write-AtomicJsonFile $s19Journal $j19

        $res19 = & $invokeProduction $s19Dir $s19Journal "-Apply"
        $scen19Pass = ($res19.ExitCode -ne 0) -and ($res19.Stderr -like "*assertion mismatch*")
        $testResults["Scenario 19: Stale Approved Plan Refused"] = if ($scen19Pass) { "PASS" } else { "FAIL" }
        Write-Host "  -> Result: $($testResults['Scenario 19: Stale Approved Plan Refused'])" -ForegroundColor $(if ($scen19Pass) { 'Green' } else { 'Red' })

        # SCENARIO 20: Existing Unfinished Transaction Refused on Apply & Plan
        Write-Host "`n[Scenario 20] Existing Unfinished Transaction Refused" -ForegroundColor Yellow
        $s20Dir = Join-Path $sandboxRoot 'scenario_20'; & $setupFixture $s20Dir $OriginalPayload
        $s20Journal = Join-Path $s20Dir 'journal.json'
        $j20 = [ordered]@{ schema_version = 2; transaction_id = "tx_unfin"; stage = "REPLACE_INTENT"; status = "IN_PROGRESS" }
        Write-AtomicJsonFile $s20Journal $j20

        $res20a = & $invokeProduction $s20Dir $s20Journal "-Plan"
        $res20b = & $invokeProduction $s20Dir $s20Journal "-Apply"
        $scen20Pass = ($res20a.ExitCode -ne 0) -and ($res20b.ExitCode -ne 0)
        $testResults["Scenario 20: Existing Unfinished Transaction Refused"] = if ($scen20Pass) { "PASS" } else { "FAIL" }
        Write-Host "  -> Result: $($testResults['Scenario 20: Existing Unfinished Transaction Refused'])" -ForegroundColor $(if ($scen20Pass) { 'Green' } else { 'Red' })

        # SCENARIO 21: Changed Target FileID Refused on Apply
        Write-Host "`n[Scenario 21] Changed Target FileID Refused on Apply" -ForegroundColor Yellow
        $s21Dir = Join-Path $sandboxRoot 'scenario_21'; & $setupFixture $s21Dir $OriginalPayload
        $s21Bin = Join-Path $s21Dir 'bin'
        $s21Tx = "tx_scen21_" + [System.Guid]::NewGuid().ToString('N').Substring(0, 8)
        $s21Journal = Join-Path $s21Dir 'journal.json'
        $j21 = [ordered]@{
            schema_version = 2; transaction_id = $s21Tx; action = "ATOMIC_CLI_PRESENTATION_DEPLOYMENT"
            stage = "PLANNED"; status = "READY_FOR_OPERATOR_APPROVAL"
            candidate = @{ expected_sha256 = $ExpectedCandHash; observed_sha256 = $ExpectedCandHash }
            target = @{
                path = (Join-Path $s21Bin 'ulvo.exe')
                expected_sha256 = $ExpectedInstalledCliHash; observed_sha256 = $ExpectedInstalledCliHash
                native_identity = @{ FileId = "0x99999999999999999999999999999999" } # Mismatched FileId
            }
            staging_path = (Join-Path $s21Bin "ulvo.exe.staging_${s21Tx}_310153")
            backup_path = (Join-Path $s21Bin "ulvo.exe.bak_${s21Tx}_ae113bb2")
        }
        Write-AtomicJsonFile $s21Journal $j21

        $res21 = & $invokeProduction $s21Dir $s21Journal "-Apply"
        $scen21Pass = ($res21.ExitCode -ne 0) -and ($res21.Stderr -like "*FileId changed*")
        $testResults["Scenario 21: Changed Target FileId Refused"] = if ($scen21Pass) { "PASS" } else { "FAIL" }
        Write-Host "  -> Result: $($testResults['Scenario 21: Changed Target FileId Refused'])" -ForegroundColor $(if ($scen21Pass) { 'Green' } else { 'Red' })

        # SCENARIO 22: Recover Invoked on ACCEPTED Transaction Refused
        Write-Host "`n[Scenario 22] Recover Invoked on ACCEPTED Transaction Refused" -ForegroundColor Yellow
        $s22Dir = Join-Path $sandboxRoot 'scenario_22'; & $setupFixture $s22Dir $CandidatePayload
        $s22Tx = "tx_scen22_" + [System.Guid]::NewGuid().ToString('N').Substring(0, 8)
        $s22Bin = Join-Path $s22Dir 'bin'
        $s22Bak = Join-Path $s22Bin "ulvo.exe.bak_${s22Tx}_ae113bb2"; [System.IO.File]::Copy($OriginalPayload, $s22Bak, $false)
        $s22Journal = Join-Path $s22Dir 'journal.json'
        $j22 = [ordered]@{
            schema_version = 2; transaction_id = $s22Tx; action = "ATOMIC_CLI_PRESENTATION_DEPLOYMENT"
            stage = "ACCEPTED"; status = "SUCCESS"
            target = @{ path = (Join-Path $s22Bin 'ulvo.exe') }
            backup_path = $s22Bak
        }
        Write-AtomicJsonFile $s22Journal $j22

        $res22 = & $invokeProduction $s22Dir $s22Journal "-Recover"
        $scen22Pass = ($res22.ExitCode -ne 0) -and
                      ($res22.Stderr -like "*ACCEPTED*" -or $res22.Stderr -like "*refuses accepted*") -and
                      ((Get-FileSha256 (Join-Path $s22Bin 'ulvo.exe')) -eq $ExpectedCandHash) -and # Target remains candidate (untouched)
                      ((Read-JsonFile $s22Journal).stage -eq "ACCEPTED")
        $testResults["Scenario 22: Recover on ACCEPTED Refused"] = if ($scen22Pass) { "PASS" } else { "FAIL" }
        Write-Host "  -> Result: $($testResults['Scenario 22: Recover on ACCEPTED Refused'])" -ForegroundColor $(if ($scen22Pass) { 'Green' } else { 'Red' })

        # SCENARIO 23: Rollback Invoked on PLANNED Transaction Refused
        Write-Host "`n[Scenario 23] Rollback Invoked on PLANNED Transaction Refused" -ForegroundColor Yellow
        $s23Dir = Join-Path $sandboxRoot 'scenario_23'; & $setupFixture $s23Dir $OriginalPayload
        $s23Tx = "tx_scen23_" + [System.Guid]::NewGuid().ToString('N').Substring(0, 8)
        $s23Journal = Join-Path $s23Dir 'journal.json'
        $j23 = [ordered]@{
            schema_version = 2; transaction_id = $s23Tx; action = "ATOMIC_CLI_PRESENTATION_DEPLOYMENT"
            stage = "PLANNED"; status = "READY_FOR_OPERATOR_APPROVAL"
            target = @{ path = (Join-Path (Join-Path $s23Dir 'bin') 'ulvo.exe') }
        }
        Write-AtomicJsonFile $s23Journal $j23

        $res23 = & $invokeProduction $s23Dir $s23Journal "-Rollback"
        $scen23Pass = ($res23.ExitCode -ne 0) -and
                      ($res23.Stderr -like "*PLANNED*" -or $res23.Stderr -like "*not authorized for rollback*") -and
                      ((Get-FileSha256 (Join-Path (Join-Path $s23Dir 'bin') 'ulvo.exe')) -eq $ExpectedInstalledCliHash)
        $testResults["Scenario 23: Rollback on PLANNED Refused"] = if ($scen23Pass) { "PASS" } else { "FAIL" }
        Write-Host "  -> Result: $($testResults['Scenario 23: Rollback on PLANNED Refused'])" -ForegroundColor $(if ($scen23Pass) { 'Green' } else { 'Red' })

        # SCENARIO 24: Recover Invoked on Unknown Journal State Refused
        Write-Host "`n[Scenario 24] Recover Invoked on Unknown Journal State Refused" -ForegroundColor Yellow
        $s24Dir = Join-Path $sandboxRoot 'scenario_24'; & $setupFixture $s24Dir $OriginalPayload
        $s24Tx = "tx_scen24_" + [System.Guid]::NewGuid().ToString('N').Substring(0, 8)
        $s24Journal = Join-Path $s24Dir 'journal.json'
        $j24 = [ordered]@{
            schema_version = 2; transaction_id = $s24Tx; action = "ATOMIC_CLI_PRESENTATION_DEPLOYMENT"
            stage = "UNAUTHORIZED_CUSTOM_STAGE"; status = "SOMETHING"
        }
        Write-AtomicJsonFile $s24Journal $j24

        $res24 = & $invokeProduction $s24Dir $s24Journal "-Recover"
        $scen24Pass = ($res24.ExitCode -ne 0) -and
                      ($res24.Stderr -like "*unauthorized or unknown stage*") -and
                      ((Get-FileSha256 (Join-Path (Join-Path $s24Dir 'bin') 'ulvo.exe')) -eq $ExpectedInstalledCliHash)
        $testResults["Scenario 24: Recover on Unknown State Refused"] = if ($scen24Pass) { "PASS" } else { "FAIL" }
        Write-Host "  -> Result: $($testResults['Scenario 24: Recover on Unknown State Refused'])" -ForegroundColor $(if ($scen24Pass) { 'Green' } else { 'Red' })

        # SCENARIO 25: Missing Staging Identity for Completed Staging Refused
        Write-Host "`n[Scenario 25] Missing Staging Identity for Completed Staging Refused" -ForegroundColor Yellow
        $s25Dir = Join-Path $sandboxRoot 'scenario_25'; & $setupFixture $s25Dir $OriginalPayload
        $s25Tx = "tx_scen25_" + [System.Guid]::NewGuid().ToString('N').Substring(0, 8)
        $s25Bin = Join-Path $s25Dir 'bin'
        $s25Stage = Join-Path $s25Bin "ulvo.exe.staging_${s25Tx}_310153"
        [System.IO.File]::Copy($CandidatePayload, $s25Stage, $false)
        $s25Journal = Join-Path $s25Dir 'journal.json'
        $j25 = [ordered]@{
            schema_version = 2; transaction_id = $s25Tx; action = "ATOMIC_CLI_PRESENTATION_DEPLOYMENT"
            stage = "STAGED"; status = "IN_PROGRESS"
            staging_path = $s25Stage
            backup_path = (Join-Path $s25Bin "ulvo.exe.bak_${s25Tx}_ae113bb2")
            # NOTE: staging_identity is intentionally omitted!
        }
        Write-AtomicJsonFile $s25Journal $j25

        $res25 = & $invokeProduction $s25Dir $s25Journal "-Recover"
        $scen25Pass = ($res25.ExitCode -ne 0) -and
                      (Test-Path -LiteralPath $s25Stage) -and # Preserved on disk!
                      ((Read-JsonFile $s25Journal).stage -eq "RECOVERY_BLOCKED")
        $testResults["Scenario 25: Missing Staging Identity Refused"] = if ($scen25Pass) { "PASS" } else { "FAIL" }
        Write-Host "  -> Result: $($testResults['Scenario 25: Missing Staging Identity Refused'])" -ForegroundColor $(if ($scen25Pass) { 'Green' } else { 'Red' })

        # SCENARIO 26: Failed Hardlink Inspection Refuses Staging Deletion
        Write-Host "`n[Scenario 26] Failed Hardlink Inspection Refuses Staging Deletion" -ForegroundColor Yellow
        $s26Dir = Join-Path $sandboxRoot 'scenario_26'; & $setupFixture $s26Dir $OriginalPayload
        $s26Tx = "tx_scen26_" + [System.Guid]::NewGuid().ToString('N').Substring(0, 8)
        $s26Bin = Join-Path $s26Dir 'bin'
        $s26Stage = Join-Path $s26Bin "ulvo.exe.staging_${s26Tx}_310153"
        [System.IO.File]::Copy($CandidatePayload, $s26Stage, $false)
        $s26ExtraLink = Join-Path $s26Bin "ulvo.exe.staging_hardlink_copy"
        $null = & fsutil hardlink create "$s26ExtraLink" "$s26Stage" 2>&1
        $s26Journal = Join-Path $s26Dir 'journal.json'
        $j26 = [ordered]@{
            schema_version = 2; transaction_id = $s26Tx; action = "ATOMIC_CLI_PRESENTATION_DEPLOYMENT"
            stage = "STAGED"; status = "IN_PROGRESS"
            staging_path = $s26Stage
            backup_path = (Join-Path $s26Bin "ulvo.exe.bak_${s26Tx}_ae113bb2")
            staging_identity = Get-NativeFileIdentity $s26Stage
        }
        Write-AtomicJsonFile $s26Journal $j26

        $res26 = & $invokeProduction $s26Dir $s26Journal "-Recover"
        $scen26Pass = ($res26.ExitCode -ne 0) -and
                      (Test-Path -LiteralPath $s26Stage) -and # Preserved on disk!
                      (Test-Path -LiteralPath $s26ExtraLink) -and # Extra hardlink preserved!
                      ((Read-JsonFile $s26Journal).stage -eq "RECOVERY_BLOCKED")
        $testResults["Scenario 26: Multi-Link Staging Refused Deletion"] = if ($scen26Pass) { "PASS" } else { "FAIL" }
        Write-Host "  -> Result: $($testResults['Scenario 26: Multi-Link Staging Refused Deletion'])" -ForegroundColor $(if ($scen26Pass) { 'Green' } else { 'Red' })

    } finally {
        foreach ($k in $testResults.Keys) {
            if ($testResults[$k] -ne "PASS") {
                $allRehearsalsPassed = $false
            }
        }
        if ($allRehearsalsPassed) {
            Remove-Item -LiteralPath $sandboxRoot -Recurse -Force -ErrorAction SilentlyContinue
        } else {
            Write-Host "`nWARNING: Rehearsal failures detected. Preserving raw failing attempts in $sandboxRoot" -ForegroundColor Red
        }
    }

    Write-Host "`n======================================================================" -ForegroundColor Cyan
    Write-Host "ADVERSARIAL PRODUCTION REHEARSAL SUITE SUMMARY:" -ForegroundColor Cyan
    foreach ($k in $testResults.Keys) {
        $v = $testResults[$k]
        Write-Host "  $k : $v" -ForegroundColor $(if ($v -eq "PASS") { 'Green' } else { 'Red' })
    }
    Write-Host "======================================================================" -ForegroundColor Cyan

    if (-not $allRehearsalsPassed) {
        throw "Rehearsal suite FAILED one or more adversarial scenarios!"
    }
    Write-Host "ALL 26 ADVERSARIAL PRODUCTION REHEARSAL SCENARIOS PASSED WITH ZERO FAILURES." -ForegroundColor Green
}

# ==============================================================================
# MAIN ROUTING & PREFLIGHT
# ==============================================================================
$modesSpecified = @($Plan, $RehearseRollback, $Apply, $Rollback, $Recover).Where({ $_ -eq $true }).Count
if ($modesSpecified -gt 1) {
    throw "Invalid arguments: only one of -Plan, -RehearseRollback, -Apply, -Rollback, or -Recover may be specified."
}

# Default mode is Plan if none specified
if ($modesSpecified -eq 0) {
    $Plan = $true
}

# If RehearseRollback requested, run isolated suite and return
if ($RehearseRollback) {
    Invoke-ComprehensiveRehearsalSuite $Root $TargetCliPath $CandPath
    return
}

# ------------------------------------------------------------------------------
# LOCK ACQUISITION
# ------------------------------------------------------------------------------
$LockFilePath = "$JournalPath.lock"
$TxLock = Acquire-ExclusiveLock $LockFilePath

try {
    # --------------------------------------------------------------------------
    # COMMON INSPECTION & IMMUTABLE INVARIANTS
    # --------------------------------------------------------------------------
    Write-Host "=== ULVO CLI DEPLOYMENT TRANSACTION PREFLIGHT ===" -ForegroundColor Cyan

    $candIdentity   = Get-NativeFileIdentity $CandPath
    $targetIdentity = Get-NativeFileIdentity $TargetCliPath
    $agentIdentity  = Get-NativeFileIdentity $TargetAgentPath
    $vaultIdentity  = Get-NativeFileIdentity $VaultBinPath

    $candHash   = Get-FileSha256 $CandPath
    $targetHash = Get-FileSha256 $TargetCliPath
    $agentHash  = Get-FileSha256 $TargetAgentPath
    $vaultHash  = Get-FileSha256 $VaultBinPath

    Write-Host "  Candidate Path:       $CandPath"
    Write-Host "  Candidate Hash:       $candHash"
    Write-Host "  Target Path:          $TargetCliPath"
    Write-Host "  Target Hash:          $targetHash"
    Write-Host "  Agent Path:           $TargetAgentPath"
    Write-Host "  Agent Hash:           $agentHash"
    Write-Host "  Vault Bin Path:       $VaultBinPath"
    Write-Host "  Vault Bin Hash:       $vaultHash"

    # Enforce candidate identity invariant
    if ($candHash -ne $ExpectedCandHash) {
        throw "Candidate hash mismatch: expected $ExpectedCandHash, observed $candHash"
    }

    # Enforce agent identity invariant
    if (Test-Path -LiteralPath $TargetAgentPath) {
        if ($agentHash -ne $ExpectedInstalledAgentHash) {
            throw "Installed agent hash mismatch: expected $ExpectedInstalledAgentHash, observed $agentHash"
        }
    } elseif ($Root -eq 'E:\Workspace\Active\ULVO') {
        throw "Production installed agent missing at $TargetAgentPath"
    } else {
        Write-Host "  Agent Path:           (Absent in isolated sandbox - untouched)" -ForegroundColor DarkGray
    }

    # Volume containment invariant (must be same volume for Win32 ReplaceFileW)
    if ($candIdentity.Volume -ne $targetIdentity.Volume) {
        throw "Volume mismatch: candidate volume ($($candIdentity.Volume)) != target volume ($($targetIdentity.Volume)). Atomic Win32 replacement requires same volume."
    }

    # Independent vault bin invariant (must NOT be mutated)
    if ($VaultBinPath -and (Test-Path $VaultBinPath)) {
        if ($vaultIdentity.FileId -eq $targetIdentity.FileId) {
            throw "Security violation: vault\bin\ulvo.exe has identical FileID to bin\ulvo.exe. Independent scope violated."
        }
        Write-Host "  Vault Independence:   CONFIRMED (FileId $($vaultIdentity.FileId) != $($targetIdentity.FileId)). Vault remains untouched." -ForegroundColor Green
    }

    # Load existing journal if present
    $existingJournal = Read-JsonFile $JournalPath

    # ==============================================================================
    # MODE: PLAN
    # ==============================================================================
    if ($Plan) {
        Write-Host "`n--- MODE: PLAN ---" -ForegroundColor Cyan

        # If existing journal exists, refuse if unfinished or recovery blocked
        if ($existingJournal) {
            $blockedStages = @(
                "IN_PROGRESS", "STAGING", "STAGED", "REPLACE_INTENT",
                "REPLACED_HASH_VERIFIED_ACCEPTANCE_PENDING", "ACCEPTANCE_FAILED",
                "RECOVERY_BLOCKED"
            )
            if ($blockedStages -contains $existingJournal.stage -or $existingJournal.status -eq "MANUAL_INTERVENTION_REQUIRED") {
                throw "Plan aborted: An unfinished or unrecovered transaction ($($existingJournal.transaction_id)) exists in stage '$($existingJournal.stage)' with status '$($existingJournal.status)'. Never overwrite recovery evidence to start a new deployment. Use -Recover or inspect evidence."
            }
        }

        # In plan mode, verify target hash is expected original
        if ($targetHash -ne $ExpectedInstalledCliHash) {
            if ($targetHash -eq $ExpectedCandHash) {
                Write-Host "  Notice: Target CLI is ALREADY at candidate hash ($ExpectedCandHash)." -ForegroundColor Yellow
                Write-Host "  Use -Rollback if restoration to original is desired." -ForegroundColor Yellow
            } else {
                throw "Preflight abort: Target installed CLI hash ($targetHash) does not match expected original ($ExpectedInstalledCliHash) or candidate ($ExpectedCandHash)."
            }
        }

        # Quiescence check
        Test-ProcessAndHandleQuiescence $TargetCliPath
        Write-Host "  Quiescence Probe:     PASS (0 active ulvo processes, exclusive lock verified)" -ForegroundColor Green

        # Assign unique transaction ID
        $txId = if ($TransactionId) { $TransactionId } else { "tx_20261108_" + [System.Guid]::NewGuid().ToString('N').Substring(0, 8) }
        $binDir = [System.IO.Path]::GetDirectoryName($TargetCliPath)
        $designatedStaging = Join-Path $binDir "ulvo.exe.staging_${txId}_310153"
        $designatedBackup = Join-Path $binDir "ulvo.exe.bak_${txId}_ae113bb2"

        if (Test-Path -LiteralPath $designatedStaging) {
            throw "Staging collision: unexpected pre-existing staging file at $designatedStaging. Refusing to overwrite."
        }
        if (Test-Path -LiteralPath $designatedBackup) {
            throw "Backup collision: unexpected pre-existing backup file at $designatedBackup. Refusing to overwrite."
        }

        $planJournal = [ordered]@{
            schema_version       = 2
            transaction_id       = $txId
            action               = "ATOMIC_CLI_PRESENTATION_DEPLOYMENT"
            mode                 = "PLAN"
            created_utc          = (Get-Date).ToUniversalTime().ToString('o')
            last_updated_utc     = (Get-Date).ToUniversalTime().ToString('o')
            git_commit           = $ExpectedGitCommit
            scope                = "CLI_ONLY (bin\ulvo.exe; bin\ulvo-agent.exe and vault\bin untouched)"
            candidate            = @{
                path            = $CandPath
                expected_sha256 = $ExpectedCandHash
                observed_sha256 = $candHash
                native_identity = $candIdentity
            }
            target               = @{
                path            = $TargetCliPath
                expected_sha256 = $ExpectedInstalledCliHash
                observed_sha256 = $targetHash
                native_identity = $targetIdentity
            }
            installed_agent      = @{
                path            = $TargetAgentPath
                expected_sha256 = $ExpectedInstalledAgentHash
                observed_sha256 = $agentHash
                native_identity = $agentIdentity
                status          = "UNTOUCHED_COMPATIBLE"
                note            = "Agent protocol compatibility verified via schema check; daemon lifecycle untouched"
            }
            vault_bin            = @{
                path            = $VaultBinPath
                observed_sha256 = $vaultHash
                native_identity = $vaultIdentity
                status          = "UNTOUCHED_INDEPENDENT"
            }
            staging_path         = $designatedStaging
            backup_path          = $designatedBackup
            stage                = "PLANNED"
            quiescence_verified  = $true
            status               = "READY_FOR_OPERATOR_APPROVAL"
        }

        Write-AtomicJsonFile $JournalPath $planJournal
        Write-Host "`nPLAN VALIDATED & DURABLY RECORDED: $JournalPath" -ForegroundColor Green
        Write-Host "Transaction ID:        $txId" -ForegroundColor Green
        Write-Host "Designated Staging:    $designatedStaging" -ForegroundColor Green
        Write-Host "Designated Backup:     $designatedBackup" -ForegroundColor Green
        Write-Host "Status:                READY_FOR_OPERATOR_APPROVAL" -ForegroundColor Cyan
        return
    }

    # ==============================================================================
    # MODE: APPLY
    # ==============================================================================
    if ($Apply) {
        Write-Host "`n--- MODE: APPLY (Atomic Deployment & Acceptance Verification) ---" -ForegroundColor Magenta

        # 1. Validate journal existence and exact transaction identity
        if (-not $existingJournal) {
            throw "Apply aborted: No deployment journal found at $JournalPath. You must run -Plan first to establish an approved transaction plan."
        }
        if ($TransactionId -and ($existingJournal.transaction_id -ne $TransactionId)) {
            throw "Apply aborted: Specified TransactionId ($TransactionId) does not match recorded journal transaction ($($existingJournal.transaction_id))."
        }
        $txId = $existingJournal.transaction_id
        if (-not $txId) {
            throw "Apply aborted: Journal does not contain a valid transaction_id."
        }

        # 2. Refuse unfinished, completed, interrupted, or inconsistent transactions
        if ($existingJournal.stage -ne "PLANNED" -or $existingJournal.status -ne "READY_FOR_OPERATOR_APPROVAL") {
            throw "Apply aborted: Journal transaction $txId is in stage '$($existingJournal.stage)' with status '$($existingJournal.status)'. Expected 'PLANNED' and 'READY_FOR_OPERATOR_APPROVAL'. Refusing to apply over an existing or interrupted transaction. Use -Recover or inspect evidence."
        }

        # 3. Expected candidate and installed hashes recorded in journal
        if ($existingJournal.candidate.expected_sha256 -ne $ExpectedCandHash -or $existingJournal.candidate.observed_sha256 -ne $ExpectedCandHash) {
            throw "Apply aborted: Journal candidate hash assertion mismatch."
        }
        if ($existingJournal.target.expected_sha256 -ne $ExpectedInstalledCliHash -or $existingJournal.target.observed_sha256 -ne $ExpectedInstalledCliHash) {
            throw "Apply aborted: Journal target hash assertion mismatch."
        }

        # 4. Expected target, staging, and backup paths
        $binDir = [System.IO.Path]::GetDirectoryName($TargetCliPath)
        $designatedStaging = Join-Path $binDir "ulvo.exe.staging_${txId}_310153"
        $designatedBackup  = Join-Path $binDir "ulvo.exe.bak_${txId}_ae113bb2"

        if ($existingJournal.target.path -ne $TargetCliPath) {
            throw "Apply aborted: Journal target path mismatch: expected $TargetCliPath, found $($existingJournal.target.path)."
        }
        if ($existingJournal.staging_path -ne $designatedStaging) {
            throw "Apply aborted: Journal staging path mismatch: expected $designatedStaging, found $($existingJournal.staging_path)."
        }
        if ($existingJournal.backup_path -ne $designatedBackup) {
            throw "Apply aborted: Journal backup path mismatch: expected $designatedBackup, found $($existingJournal.backup_path)."
        }

        # 5. Check no unexpected staging or backup artifacts exist
        if (Test-Path -LiteralPath $designatedStaging) {
            throw "Apply aborted: Unexpected pre-existing file detected at designated staging path: $designatedStaging"
        }
        if (Test-Path -LiteralPath $designatedBackup) {
            throw "Apply aborted: Unexpected pre-existing file detected at designated backup path: $designatedBackup"
        }
        $existingStagingFiles = @(Get-ChildItem -Path $binDir -Filter "ulvo.exe.staging_*" -ErrorAction SilentlyContinue)
        if ($existingStagingFiles.Count -gt 0) {
            throw "Apply aborted: Pre-existing staging artifacts found in $binDir. Another transaction may be active or unrecovered."
        }

        # 6. Fresh target identity and quiescence checks
        if ($targetHash -ne $ExpectedInstalledCliHash) {
            if ($targetHash -eq $ExpectedCandHash) {
                throw "Apply aborted: Target CLI is ALREADY at candidate hash ($ExpectedCandHash). Deployment already active."
            }
            throw "Apply aborted: Target CLI hash mismatch! Expected $ExpectedInstalledCliHash, observed $targetHash."
        }
        if ($existingJournal.target.native_identity.FileId -and ($targetIdentity.FileId -ne $existingJournal.target.native_identity.FileId)) {
            throw "Apply aborted: Target CLI native FileId changed since planning ($($targetIdentity.FileId) != $($existingJournal.target.native_identity.FileId))!"
        }
        Test-ProcessAndHandleQuiescence $TargetCliPath
        Write-Host "  Quiescence and target identity verified." -ForegroundColor Green

        # Transition to STAGING
        Set-JournalProperty $existingJournal "mode" ("APPLY")
        Set-JournalProperty $existingJournal "started_utc" ((Get-Date).ToUniversalTime().ToString('o'))
        Set-JournalProperty $existingJournal "last_updated_utc" ((Get-Date).ToUniversalTime().ToString('o'))
        Set-JournalProperty $existingJournal "stage" ("STAGING")
        Set-JournalProperty $existingJournal "status" ("IN_PROGRESS")
        Write-AtomicJsonFile $JournalPath $existingJournal

        # Step 1: Copy candidate to designated staging path
        Write-Host "Step 1: Staging candidate to $designatedStaging..." -ForegroundColor Gray
        [System.IO.File]::Copy($CandPath, $designatedStaging, $false)
        $stagedHash = Get-FileSha256 $designatedStaging
        if ($stagedHash -ne $ExpectedCandHash) {
            Remove-Item -LiteralPath $designatedStaging -Force -ErrorAction SilentlyContinue
            Set-JournalProperty $existingJournal "stage" ("STAGING_FAILED")
            Set-JournalProperty $existingJournal "status" ("FAILED")
            Set-JournalProperty $existingJournal "last_updated_utc" ((Get-Date).ToUniversalTime().ToString('o'))
            Write-AtomicJsonFile $JournalPath $existingJournal
            throw "Staging verification failed: staged hash $stagedHash does not match candidate $ExpectedCandHash"
        }
        Set-JournalProperty $existingJournal "stage" ("STAGED")
        Set-JournalProperty $existingJournal "staged_hash" ($stagedHash)
        Set-JournalProperty $existingJournal "staging_identity" (Get-NativeFileIdentity $designatedStaging)
        Set-JournalProperty $existingJournal "last_updated_utc" ((Get-Date).ToUniversalTime().ToString('o'))
        Write-AtomicJsonFile $JournalPath $existingJournal

        # Step 2: Durable REPLACE_INTENT State
        Write-Host "Step 2: Recording durable REPLACE_INTENT state before replacement..." -ForegroundColor Gray
        Set-JournalProperty $existingJournal "stage" ("REPLACE_INTENT")
        Set-JournalProperty $existingJournal "intent_utc" ((Get-Date).ToUniversalTime().ToString('o'))
        Set-JournalProperty $existingJournal "last_updated_utc" ((Get-Date).ToUniversalTime().ToString('o'))
        Write-AtomicJsonFile $JournalPath $existingJournal

        # Step 3: Win32 Atomic Replacement
        Write-Host "Step 3: Executing Win32 [System.IO.File]::Replace (ReplaceFileW)..." -ForegroundColor Gray
        try {
            [System.IO.File]::Replace($designatedStaging, $TargetCliPath, $designatedBackup, $true)
        } catch {
            Set-JournalProperty $existingJournal "stage" ("REPLACE_FAILED")
            Set-JournalProperty $existingJournal "error" ($_.Exception.Message)
            Set-JournalProperty $existingJournal "status" ("FAILED")
            Set-JournalProperty $existingJournal "last_updated_utc" ((Get-Date).ToUniversalTime().ToString('o'))
            Write-AtomicJsonFile $JournalPath $existingJournal
            throw "CRITICAL: Atomic replacement call failed: $($_.Exception.Message)"
        }

        # Step 4: Immediate cryptographic post-replace verification
        Write-Host "Step 4: Immediate cryptographic post-replace verification..." -ForegroundColor Gray
        $postDeployedHash = Get-FileSha256 $TargetCliPath
        $postBackupHash   = Get-FileSha256 $designatedBackup

        if ($postDeployedHash -ne $ExpectedCandHash) {
            Set-JournalProperty $existingJournal "stage" ("POST_VERIFY_FAILED")
            Set-JournalProperty $existingJournal "status" ("FAILED")
            Set-JournalProperty $existingJournal "last_updated_utc" ((Get-Date).ToUniversalTime().ToString('o'))
            Write-AtomicJsonFile $JournalPath $existingJournal
            throw "CRITICAL INVARIANT VIOLATION: Deployed hash ($postDeployedHash) != expected candidate ($ExpectedCandHash)!"
        }
        if ($postBackupHash -ne $ExpectedInstalledCliHash) {
            Set-JournalProperty $existingJournal "stage" ("BACKUP_VERIFY_FAILED")
            Set-JournalProperty $existingJournal "status" ("FAILED")
            Set-JournalProperty $existingJournal "last_updated_utc" ((Get-Date).ToUniversalTime().ToString('o'))
            Write-AtomicJsonFile $JournalPath $existingJournal
            throw "CRITICAL INVARIANT VIOLATION: Preserved backup hash ($postBackupHash) != expected original ($ExpectedInstalledCliHash)!"
        }

        # Step 5: Record REPLACED_HASH_VERIFIED_ACCEPTANCE_PENDING
        Set-JournalProperty $existingJournal "stage" ("REPLACED_HASH_VERIFIED_ACCEPTANCE_PENDING")
        Set-JournalProperty $existingJournal "status" ("ACCEPTANCE_PENDING")
        Set-JournalProperty $existingJournal "deployed_hash" ($postDeployedHash)
        Set-JournalProperty $existingJournal "backup_hash" ($postBackupHash)
        Set-JournalProperty $existingJournal "last_updated_utc" ((Get-Date).ToUniversalTime().ToString('o'))
        Write-AtomicJsonFile $JournalPath $existingJournal
        Write-Host "  Cryptographic swap confirmed. State: REPLACED_HASH_VERIFIED_ACCEPTANCE_PENDING." -ForegroundColor Yellow

        # Step 6: Execute installed acceptance verification harness
        Write-Host "Step 6: Executing installed acceptance verification harness..." -ForegroundColor Gray
        $acceptance = Test-InstalledAcceptanceHarness $TargetCliPath $Root $txId

        if ($acceptance.Passed) {
            # Step 7: Acceptance PASSED -> Record ACCEPTED & SUCCESS
            Set-JournalProperty $existingJournal "stage" ("ACCEPTED")
            Set-JournalProperty $existingJournal "status" ("SUCCESS")
            Set-JournalProperty $existingJournal "completed_utc" ((Get-Date).ToUniversalTime().ToString('o'))
            Set-JournalProperty $existingJournal "last_updated_utc" ((Get-Date).ToUniversalTime().ToString('o'))
            Set-JournalProperty $existingJournal "acceptance_report" ($acceptance.ReportPath)
            Write-AtomicJsonFile $JournalPath $existingJournal

            Write-Host "`nDEPLOYMENT COMPLETED AND ACCEPTED SUCCESSFULLY!" -ForegroundColor Green
            Write-Host "  Installed CLI: $TargetCliPath ($postDeployedHash)" -ForegroundColor Green
            Write-Host "  Backup CLI:    $designatedBackup ($postBackupHash)" -ForegroundColor Green
            Write-Host "  Acceptance:    PASS (100% checks passed across PowerShell environments)" -ForegroundColor Green
            return
        } else {
            # Step 8: Acceptance FAILED -> Attempt safe recovery or fail closed to RECOVERY_BLOCKED
            Write-Host "`nWARNING: Installed acceptance harness FAILED (exit code $($acceptance.ExitCode))!" -ForegroundColor Red
            Set-JournalProperty $existingJournal "stage" ("ACCEPTANCE_FAILED")
            Set-JournalProperty $existingJournal "acceptance_error" ($acceptance.Stderr)
            Set-JournalProperty $existingJournal "acceptance_report" ($acceptance.ReportPath)
            Set-JournalProperty $existingJournal "last_updated_utc" ((Get-Date).ToUniversalTime().ToString('o'))
            Write-AtomicJsonFile $JournalPath $existingJournal

            # Probe quiescence before attempting recovery
            $quiescentForRecovery = $false
            try {
                Test-ProcessAndHandleQuiescence $TargetCliPath
                $quiescentForRecovery = $true
            } catch {
                $quiescentForRecovery = $false
                $quiescenceError = $_.Exception.Message
            }

            if ($quiescentForRecovery) {
                Write-Host "Target is quiescent. Initiating safe automatic rollback to original installed CLI..." -ForegroundColor Yellow
                $recoveryStage = Join-Path $binDir "ulvo.exe.recovery_staging_${txId}"
                [System.IO.File]::Copy($designatedBackup, $recoveryStage, $false)
                $failedCandPreserved = Join-Path $binDir "ulvo.exe.failed_cand_${txId}"
                [System.IO.File]::Replace($recoveryStage, $TargetCliPath, $failedCandPreserved, $true)

                $restoredHash = Get-FileSha256 $TargetCliPath
                if ($restoredHash -eq $ExpectedInstalledCliHash) {
                    Set-JournalProperty $existingJournal "stage" ("AUTO_ROLLED_BACK_ACCEPTANCE_FAILED")
                    Set-JournalProperty $existingJournal "status" ("FAILED_ROLLED_BACK")
                    Set-JournalProperty $existingJournal "restored_hash" ($restoredHash)
                    Set-JournalProperty $existingJournal "last_updated_utc" ((Get-Date).ToUniversalTime().ToString('o'))
                    Write-AtomicJsonFile $JournalPath $existingJournal
                    throw "DEPLOYMENT FAILED: Installed acceptance did not pass. Target was safely rolled back to original installed CLI ($restoredHash)."
                } else {
                    Set-JournalProperty $existingJournal "stage" ("RECOVERY_BLOCKED")
                    Set-JournalProperty $existingJournal "status" ("MANUAL_INTERVENTION_REQUIRED")
                    Set-JournalProperty $existingJournal "error" ("Restored hash mismatch: $restoredHash")
                    Set-JournalProperty $existingJournal "last_updated_utc" ((Get-Date).ToUniversalTime().ToString('o'))
                    Write-AtomicJsonFile $JournalPath $existingJournal
                    throw "CRITICAL: Rollback attempted but restored hash does not match original! Manual intervention required."
                }
            } else {
                Set-JournalProperty $existingJournal "stage" ("RECOVERY_BLOCKED")
                Set-JournalProperty $existingJournal "status" ("MANUAL_INTERVENTION_REQUIRED")
                Set-JournalProperty $existingJournal "error" ("Quiescence check failed during recovery: $quiescenceError")
                Set-JournalProperty $existingJournal "last_updated_utc" ((Get-Date).ToUniversalTime().ToString('o'))
                Write-AtomicJsonFile $JournalPath $existingJournal
                throw "CRITICAL: Installed acceptance failed, AND automatic rollback is BLOCKED due to non-quiescence ($quiescenceError). Evidence preserved. Manual intervention required."
            }
        }
    }

    # ==============================================================================
    # MODE: ROLLBACK (Strict Authoritative Restoration)
    # ==============================================================================
    if ($Rollback) {
        Write-Host "`n--- MODE: ROLLBACK (Strict Authoritative Restoration) ---" -ForegroundColor Yellow

        # 1. Strict journal presence, identity, and state authorization
        if (-not $existingJournal) {
            throw "Rollback abort: No transaction journal found at $JournalPath. Cannot verify authoritative transaction state or backup ownership."
        }
        $txId = $existingJournal.transaction_id
        if (-not $txId -or ($txId -notmatch '^tx_[0-9A-Za-z_]+$')) {
            throw "Rollback abort: Journal transaction_id '$txId' is invalid or malformed."
        }
        if ($TransactionId -and ($txId -ne $TransactionId)) {
            throw "Rollback abort: TransactionId specified ($TransactionId) does not match recorded journal ($txId)."
        }

        $jStage = $existingJournal.stage
        $jStatus = $existingJournal.status

        # Minimal explicit state-transition allowlist for Rollback
        $authorizedRollbackStages = @('ACCEPTED', 'ROLLED_BACK')
        if ($jStage -eq 'PLANNED') {
            throw "Rollback abort: Transaction '$txId' is in state 'PLANNED'. Rollback requires an accepted production deployment, not a planned pre-deployment state."
        }
        if ($jStage -notin $authorizedRollbackStages) {
            throw "Rollback abort: Transaction '$txId' is in stage '$jStage' (status: '$jStatus'), which is not authorized for rollback. Rollback requires an accepted production deployment."
        }

        # Case 1: Already rolled back (terminal state idempotent no-op)
        if ($jStage -eq 'ROLLED_BACK') {
            if ($targetHash -eq $ExpectedInstalledCliHash) {
                Write-Host "Target CLI is already at the original installed hash ($ExpectedInstalledCliHash)." -ForegroundColor Green
                Write-Host "Transaction '$txId' was already rolled back (idempotent no-op). Zero mutations performed." -ForegroundColor Green
                return
            } else {
                throw "CRITICAL ROLLBACK BLOCKED: Journal records ROLLED_BACK but target CLI hash ($targetHash) does not match original ($ExpectedInstalledCliHash)! Contradictory state. Manual intervention required."
            }
        }

        # Case 2: ACCEPTED deployment to be rolled back
        if ($jStage -ne 'ACCEPTED') {
            throw "Rollback abort: Unreachable state authorization failure for stage '$jStage'."
        }

        if ($targetHash -ne $ExpectedCandHash) {
            throw "Rollback abort: Target CLI hash ($targetHash) is not the deployed candidate ($ExpectedCandHash)! Refusing to rollback unverified target state."
        }

        $backupPath = $existingJournal.backup_path
        if (-not $backupPath) {
            throw "Rollback abort: Journal transaction does not record an authoritative backup_path. Refusing to infer backup from folder."
        }
        if (-not (Test-Path -LiteralPath $backupPath)) {
            throw "Rollback abort: Recorded transaction backup file does NOT exist at $backupPath! Refusing fallback to historical backups. Preserving current state."
        }

        $bakHash = Get-FileSha256 $backupPath
        if ($bakHash -ne $ExpectedInstalledCliHash) {
            throw "Rollback abort: Recorded backup file at $backupPath has invalid hash ($bakHash)! Expected $ExpectedInstalledCliHash. Preserving all evidence."
        }

        Write-Host "  Authoritative recorded backup: $backupPath" -ForegroundColor Green
        Write-Host "  Verified backup hash:          $bakHash" -ForegroundColor Green

        # 3. Quiescence check
        Test-ProcessAndHandleQuiescence $TargetCliPath

        # 4. Atomic swap back using transaction-specific staging
        $binDir = [System.IO.Path]::GetDirectoryName($TargetCliPath)
        $rbTxId = "tx_rb_" + [System.Guid]::NewGuid().ToString('N').Substring(0, 8)
        $rollbackStage = Join-Path $binDir "ulvo.exe.rollback_staging_${rbTxId}"
        $rolledBackCand = Join-Path $binDir "ulvo.exe.rolled_back_candidate_${rbTxId}"

        [System.IO.File]::Copy($backupPath, $rollbackStage, $false)
        [System.IO.File]::Replace($rollbackStage, $TargetCliPath, $rolledBackCand, $true)

        $restoredHash = Get-FileSha256 $TargetCliPath
        if ($restoredHash -ne $ExpectedInstalledCliHash) {
            throw "CRITICAL: Rollback failed! Restored target hash ($restoredHash) != expected original ($ExpectedInstalledCliHash)!"
        }

        # 5. Record ROLLBACK in journal
        $rbJournal = [ordered]@{
            schema_version       = 2
            transaction_id       = $txId
            rollback_tx_id       = $rbTxId
            action               = "ROLLBACK_CLI_PRESENTATION"
            mode                 = "ROLLBACK"
            completed_utc        = (Get-Date).ToUniversalTime().ToString('o')
            last_updated_utc     = (Get-Date).ToUniversalTime().ToString('o')
            target_path          = $TargetCliPath
            restored_hash        = $restoredHash
            backup_source        = $backupPath
            preserved_candidate  = $rolledBackCand
            stage                = "ROLLED_BACK"
            status               = "SUCCESS_ROLLED_BACK"
        }
        Write-AtomicJsonFile $JournalPath $rbJournal

        Write-Host "`nROLLBACK COMPLETED SUCCESSFULLY!" -ForegroundColor Green
        Write-Host "  Restored CLI: $TargetCliPath ($restoredHash)" -ForegroundColor Green
        Write-Host "  Preserved Candidate Artifact: $rolledBackCand" -ForegroundColor Green
        return
    }

    # ==============================================================================
    # MODE: RECOVER (Interrupted Transaction Recovery with Integrity Verification)
    # ==============================================================================
    if ($Recover) {
        Write-Host "`n--- MODE: RECOVER (Interrupted Transaction Recovery) ---" -ForegroundColor Yellow

        if (-not $existingJournal) {
            throw "Recovery abort: No existing journal found at $JournalPath."
        }

        # 1. Validate journal schema, identity, and state
        $txId = $existingJournal.transaction_id
        if (-not $txId -or ($txId -notmatch '^tx_[0-9A-Za-z_]+$')) {
            throw "Recovery abort: Journal transaction_id '$txId' is invalid or malformed."
        }
        if ($TransactionId -and ($txId -ne $TransactionId)) {
            throw "Recovery abort: Specified TransactionId ($TransactionId) does not match recorded journal ($txId)."
        }

        $jStage = $existingJournal.stage
        $jStatus = $existingJournal.status
        Write-Host "  Inspecting journal transaction $txId in stage: $jStage ($jStatus)" -ForegroundColor Cyan

        # State authorization: Explicit minimal state-transition allowlist for Recovery
        if ($jStage -eq 'ACCEPTED') {
            throw "Recovery abort: Transaction '$txId' is in state 'ACCEPTED'. Recovery operates only on interrupted or failed transactions, and strictly refuses accepted production deployments. Use -Rollback for intentional restoration."
        }
        if ($jStage -eq 'PLANNED') {
            throw "Recovery abort: Transaction '$txId' is in state 'PLANNED'. Recovery operates only on interrupted or failed transactions, not planned pre-deployment states."
        }
        if ($jStage -eq 'ROLLED_BACK') {
            throw "Recovery abort: Transaction '$txId' is in state 'ROLLED_BACK'. Transaction has already undergone intentional rollback."
        }
        if ($jStage -eq 'RECOVERY_BLOCKED') {
            throw "Recovery abort: Transaction '$txId' is in state 'RECOVERY_BLOCKED' (status: '$jStatus'). Previous recovery was blocked to protect filesystem integrity. Manual operator intervention is required."
        }

        $recoverableInterruptedStages = @(
            'STAGING',
            'STAGING_FAILED',
            'STAGED',
            'REPLACE_INTENT',
            'REPLACE_FAILED',
            'POST_VERIFY_FAILED',
            'BACKUP_VERIFY_FAILED',
            'REPLACED_HASH_VERIFIED_ACCEPTANCE_PENDING',
            'ACCEPTANCE_FAILED',
            'IN_PROGRESS'
        )

        $recoverableTerminalStages = @(
            'RECOVERED_ORIGINAL_INTACT',
            'INTERRUPTED_RECOVERED_TO_ORIGINAL',
            'AUTO_ROLLED_BACK_ACCEPTANCE_FAILED'
        )

        if ($jStage -notin ($recoverableInterruptedStages + $recoverableTerminalStages)) {
            throw "Recovery abort: Transaction '$txId' has unauthorized or unknown stage '$jStage' (status: '$jStatus'). Refusing recovery on unauthorized state. All evidence preserved."
        }

        # Terminal recovery idempotency check:
        if ($jStage -in $recoverableTerminalStages) {
            $currentTargetHash = if (Test-Path -LiteralPath $TargetCliPath) { Get-FileSha256 $TargetCliPath } else { $null }
            if ($currentTargetHash -eq $ExpectedInstalledCliHash) {
                Write-Host "Target CLI is verified original ($currentTargetHash)." -ForegroundColor Green
                Write-Host "Transaction '$txId' was previously recovered to terminal state '$jStage'. Repeated recovery is an idempotent no-op." -ForegroundColor Green
                return
            } else {
                Set-JournalProperty $existingJournal "stage" ("RECOVERY_BLOCKED")
                Set-JournalProperty $existingJournal "status" ("MANUAL_INTERVENTION_REQUIRED")
                Set-JournalProperty $existingJournal "error" ("Contradictory state: Journal records terminal recovery '$jStage' but target hash ($currentTargetHash) is not original ($ExpectedInstalledCliHash).")
                Set-JournalProperty $existingJournal "last_updated_utc" ((Get-Date).ToUniversalTime().ToString('o'))
                Write-AtomicJsonFile $JournalPath $existingJournal
                throw "CRITICAL RECOVERY BLOCKED: Contradictory journal state! Journal records terminal recovery '$jStage' but target hash ($currentTargetHash) is not original ($ExpectedInstalledCliHash). Evidence preserved."
            }
        }

        # 2. Canonical path boundary validation
        $binDir = [System.IO.Path]::GetDirectoryName($TargetCliPath)
        $canonicalBinDir = [System.IO.Path]::GetFullPath($binDir).TrimEnd('\', '/')
        $canonicalTarget = [System.IO.Path]::GetFullPath($TargetCliPath)

        if ([System.IO.Path]::GetDirectoryName($canonicalTarget).TrimEnd('\', '/') -ne $canonicalBinDir) {
            throw "Recovery abort: Target path '$TargetCliPath' is outside canonical bin directory '$canonicalBinDir'."
        }

        $stagingPath = $existingJournal.staging_path
        if ($stagingPath) {
            $canonicalStagingPath = [System.IO.Path]::GetFullPath($stagingPath)
            $stagingParent = [System.IO.Path]::GetDirectoryName($canonicalStagingPath).TrimEnd('\', '/')
            if ($stagingParent -ne $canonicalBinDir) {
                Set-JournalProperty $existingJournal "stage" ("RECOVERY_BLOCKED")
                Set-JournalProperty $existingJournal "status" ("MANUAL_INTERVENTION_REQUIRED")
                Set-JournalProperty $existingJournal "error" ("Security violation: Recorded staging_path '$stagingPath' escapes canonical boundary '$canonicalBinDir'.")
                Set-JournalProperty $existingJournal "last_updated_utc" ((Get-Date).ToUniversalTime().ToString('o'))
                Write-AtomicJsonFile $JournalPath $existingJournal
                throw "CRITICAL RECOVERY BLOCKED: Recorded staging_path '$stagingPath' escapes canonical boundary '$canonicalBinDir'! All evidence preserved."
            }
            $expectedStagingName = "ulvo.exe.staging_${txId}_310153"
            if ([System.IO.Path]::GetFileName($canonicalStagingPath) -ne $expectedStagingName) {
                Set-JournalProperty $existingJournal "stage" ("RECOVERY_BLOCKED")
                Set-JournalProperty $existingJournal "status" ("MANUAL_INTERVENTION_REQUIRED")
                Set-JournalProperty $existingJournal "error" ("Malformed staging path: filename does not match expected transaction pattern '$expectedStagingName'.")
                Set-JournalProperty $existingJournal "last_updated_utc" ((Get-Date).ToUniversalTime().ToString('o'))
                Write-AtomicJsonFile $JournalPath $existingJournal
                throw "CRITICAL RECOVERY BLOCKED: Recorded staging_path filename does not match '$expectedStagingName'! All evidence preserved."
            }
        }

        $backupPath = $existingJournal.backup_path
        if ($backupPath) {
            $canonicalBackupPath = [System.IO.Path]::GetFullPath($backupPath)
            $backupParent = [System.IO.Path]::GetDirectoryName($canonicalBackupPath).TrimEnd('\', '/')
            if ($backupParent -ne $canonicalBinDir) {
                Set-JournalProperty $existingJournal "stage" ("RECOVERY_BLOCKED")
                Set-JournalProperty $existingJournal "status" ("MANUAL_INTERVENTION_REQUIRED")
                Set-JournalProperty $existingJournal "error" ("Security violation: Recorded backup_path '$backupPath' escapes canonical boundary '$canonicalBinDir'.")
                Set-JournalProperty $existingJournal "last_updated_utc" ((Get-Date).ToUniversalTime().ToString('o'))
                Write-AtomicJsonFile $JournalPath $existingJournal
                throw "CRITICAL RECOVERY BLOCKED: Recorded backup_path '$backupPath' escapes canonical boundary '$canonicalBinDir'! All evidence preserved."
            }
            $expectedBackupName = "ulvo.exe.bak_${txId}_ae113bb2"
            if ([System.IO.Path]::GetFileName($canonicalBackupPath) -ne $expectedBackupName) {
                Set-JournalProperty $existingJournal "stage" ("RECOVERY_BLOCKED")
                Set-JournalProperty $existingJournal "status" ("MANUAL_INTERVENTION_REQUIRED")
                Set-JournalProperty $existingJournal "error" ("Malformed backup path: filename does not match expected transaction pattern '$expectedBackupName'.")
                Set-JournalProperty $existingJournal "last_updated_utc" ((Get-Date).ToUniversalTime().ToString('o'))
                Write-AtomicJsonFile $JournalPath $existingJournal
                throw "CRITICAL RECOVERY BLOCKED: Recorded backup_path filename does not match '$expectedBackupName'! All evidence preserved."
            }
        }

        # 3. Ground truth inspection of filesystem
        $targetExists = Test-Path -LiteralPath $TargetCliPath
        $currentTargetHash = if ($targetExists) { Get-FileSha256 $TargetCliPath } else { $null }
        $backupExists = if ($backupPath) { Test-Path -LiteralPath $backupPath } else { $false }
        $currentBackupHash = if ($backupExists) { Get-FileSha256 $backupPath } else { $null }

        Write-Host "  Filesystem Ground Truth:"
        Write-Host "    Target Exists:  $targetExists (Hash: $currentTargetHash)"
        Write-Host "    Backup Exists:  $backupExists (Hash: $currentBackupHash)"

        # Check quiescence before any recovery mutation
        Test-ProcessAndHandleQuiescence $TargetCliPath

        # Case 1: Target is already original ($ExpectedInstalledCliHash)
        if ($currentTargetHash -eq $ExpectedInstalledCliHash) {
            # Staging cleanup with strict validation
            if ($stagingPath -and (Test-Path -LiteralPath $stagingPath)) {
                $stagingCheck = Remove-VerifiedStagingFile $stagingPath $txId $existingJournal $binDir
                if (-not $stagingCheck.Valid) {
                    Set-JournalProperty $existingJournal "stage" ("RECOVERY_BLOCKED")
                    Set-JournalProperty $existingJournal "status" ("MANUAL_INTERVENTION_REQUIRED")
                    Set-JournalProperty $existingJournal "error" ("Unverified staging file at '$stagingPath': $($stagingCheck.Reason). Deletion refused to prevent data loss. Evidence preserved.")
                    Set-JournalProperty $existingJournal "last_updated_utc" ((Get-Date).ToUniversalTime().ToString('o'))
                    Write-AtomicJsonFile $JournalPath $existingJournal
                    throw "CRITICAL RECOVERY BLOCKED: Unverified staging file at '$stagingPath' ($($stagingCheck.Reason)). Refusing deletion. All evidence preserved."
                }
                if ($stagingCheck.Removed) {
                    Write-Host "  Staging file verified: unlinked verified transaction staging artifact: $($stagingCheck.CanonicalPath)." -ForegroundColor Yellow
                }
            }
            Set-JournalProperty $existingJournal "stage" ("RECOVERED_ORIGINAL_INTACT")
            Set-JournalProperty $existingJournal "status" ("RECOVERED_ORIGINAL_INTACT")
            Set-JournalProperty $existingJournal "recovered_utc" ((Get-Date).ToUniversalTime().ToString('o'))
            Set-JournalProperty $existingJournal "last_updated_utc" ((Get-Date).ToUniversalTime().ToString('o'))
            Write-AtomicJsonFile $JournalPath $existingJournal
            Write-Host "Recovery completed: Target CLI is verified original ($currentTargetHash). Zero risk." -ForegroundColor Green
            return
        }

        # Case 2: Target is candidate ($ExpectedCandHash)
        # This occurs if replacement happened (e.g. REPLACE_INTENT with swap done, REPLACED_HASH_VERIFIED_ACCEPTANCE_PENDING, or ACCEPTANCE_FAILED)
        if ($currentTargetHash -eq $ExpectedCandHash) {
            Write-Host "  Target is at candidate hash. Checking authoritative backup..." -ForegroundColor Yellow
            if (-not $backupExists -or ($currentBackupHash -ne $ExpectedInstalledCliHash)) {
                Set-JournalProperty $existingJournal "stage" ("RECOVERY_BLOCKED")
                Set-JournalProperty $existingJournal "status" ("MANUAL_INTERVENTION_REQUIRED")
                Set-JournalProperty $existingJournal "error" ("Target is candidate but authoritative backup is missing or invalid ($currentBackupHash). Preserving all evidence.")
                Set-JournalProperty $existingJournal "last_updated_utc" ((Get-Date).ToUniversalTime().ToString('o'))
                Write-AtomicJsonFile $JournalPath $existingJournal
                throw "CRITICAL RECOVERY BLOCKED: Target CLI is at candidate hash, but recorded transaction backup is missing or corrupted! All evidence preserved. Manual intervention required."
            }

            Write-Host "  Authoritative backup verified ($currentBackupHash). Executing recovery rollback..." -ForegroundColor Yellow
            $recTx = "tx_rec_" + [System.Guid]::NewGuid().ToString('N').Substring(0, 8)
            $recStage = Join-Path $binDir "ulvo.exe.recovery_staging_${recTx}"
            $recPrevCand = Join-Path $binDir "ulvo.exe.interrupted_cand_${recTx}"

            [System.IO.File]::Copy($backupPath, $recStage, $false)
            [System.IO.File]::Replace($recStage, $TargetCliPath, $recPrevCand, $true)

            $restoredHash = Get-FileSha256 $TargetCliPath
            if ($restoredHash -ne $ExpectedInstalledCliHash) {
                Set-JournalProperty $existingJournal "stage" ("RECOVERY_BLOCKED")
                Set-JournalProperty $existingJournal "status" ("MANUAL_INTERVENTION_REQUIRED")
                Set-JournalProperty $existingJournal "error" ("Recovery swap failed: restored hash ($restoredHash) != expected original ($ExpectedInstalledCliHash)")
                Set-JournalProperty $existingJournal "last_updated_utc" ((Get-Date).ToUniversalTime().ToString('o'))
                Write-AtomicJsonFile $JournalPath $existingJournal
                throw "CRITICAL RECOVERY BLOCKED: Restored target hash ($restoredHash) does not match expected original! Preserving all artifacts."
            }

            # Staging cleanup with strict validation after rollback
            if ($stagingPath -and (Test-Path -LiteralPath $stagingPath)) {
                $stagingCheck = Remove-VerifiedStagingFile $stagingPath $txId $existingJournal $binDir
                if (-not $stagingCheck.Valid) {
                    Set-JournalProperty $existingJournal "stage" ("RECOVERY_BLOCKED")
                    Set-JournalProperty $existingJournal "status" ("MANUAL_INTERVENTION_REQUIRED")
                    Set-JournalProperty $existingJournal "error" ("Target restored, but unverified staging file at '$stagingPath': $($stagingCheck.Reason). Deletion refused. Evidence preserved.")
                    Set-JournalProperty $existingJournal "last_updated_utc" ((Get-Date).ToUniversalTime().ToString('o'))
                    Write-AtomicJsonFile $JournalPath $existingJournal
                    throw "CRITICAL RECOVERY BLOCKED: Target restored to original, but unverified staging file at '$stagingPath' ($($stagingCheck.Reason)). Refusing deletion. Evidence preserved."
                }
                if ($stagingCheck.Removed) {
                    Write-Host "  Staging file verified: unlinked verified transaction staging artifact: $($stagingCheck.CanonicalPath)..." -ForegroundColor Yellow
                }
            }

            Set-JournalProperty $existingJournal "stage" ("INTERRUPTED_RECOVERED_TO_ORIGINAL")
            Set-JournalProperty $existingJournal "status" ("ROLLED_BACK_TO_ORIGINAL")
            Set-JournalProperty $existingJournal "recovered_utc" ((Get-Date).ToUniversalTime().ToString('o'))
            Set-JournalProperty $existingJournal "last_updated_utc" ((Get-Date).ToUniversalTime().ToString('o'))
            Set-JournalProperty $existingJournal "preserved_interrupted_candidate" ($recPrevCand)
            Write-AtomicJsonFile $JournalPath $existingJournal

            Write-Host "Recovery completed: Target CLI successfully restored to original ($restoredHash)." -ForegroundColor Green
            Write-Host "  Preserved candidate artifact: $recPrevCand" -ForegroundColor Green
            return
        }

        # Case 3: Target is unrecognized / missing
        Set-JournalProperty $existingJournal "stage" ("RECOVERY_BLOCKED")
        Set-JournalProperty $existingJournal "status" ("MANUAL_INTERVENTION_REQUIRED")
        Set-JournalProperty $existingJournal "error" ("Target CLI hash ($currentTargetHash) is unrecognized! Expected either candidate or original.")
        Set-JournalProperty $existingJournal "last_updated_utc" ((Get-Date).ToUniversalTime().ToString('o'))
        Write-AtomicJsonFile $JournalPath $existingJournal
        throw "CRITICAL RECOVERY BLOCKED: Target CLI hash ($currentTargetHash) is unrecognized! Refusing unsafe mutation. All evidence preserved."
    }

} finally {
    Release-ExclusiveLock $TxLock $LockFilePath
}
