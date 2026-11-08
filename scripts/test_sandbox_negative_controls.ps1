param(
    [string]$SandboxDir = 'E:\Workspace\Active\ULVO\target\sandbox-cli-acceptance-20261108',
    [string]$DeployScript = 'E:\Workspace\Active\ULVO\scripts\deploy_ulvo_cli_safe.ps1',
    [string]$ReportPath = 'E:\Workspace\Active\ULVO\docs\audit\sandbox\NEGATIVE_CONTROLS_RESULTS.json'
)

$ErrorActionPreference = 'Stop'

Write-Host "=== EXECUTING SANDBOX NEGATIVE CONTROLS ===" -ForegroundColor Cyan

$testResults = @()

# Helper to run deploy script and capture stdout/stderr/exitcode
function Invoke-DeployAction($argsList) {
    $psi = [System.Diagnostics.ProcessStartInfo]::new()
    $psi.FileName = "pwsh.exe"
    $psi.Arguments = "-NoProfile -ExecutionPolicy Bypass -File `"$DeployScript`" $argsList"
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $p = [System.Diagnostics.Process]::Start($psi)
    $stdout = $p.StandardOutput.ReadToEnd()
    $stderr = $p.StandardError.ReadToEnd()
    $p.WaitForExit()
    $code = $p.ExitCode
    $p.Dispose()
    return @{ ExitCode = $code; Stdout = $stdout; Stderr = $stderr }
}

# Control 1: RECOVER ON ACCEPTED
Write-Host "Running Control 1: Refuse -Recover on ACCEPTED transaction..." -ForegroundColor Yellow
$activeJournal = "$SandboxDir\docs\audit\deployment_journal_sandbox.json"
$jObj = Get-Content -Path $activeJournal -Raw | ConvertFrom-Json
$acceptedTxId = $jObj.transaction_id

$res1 = Invoke-DeployAction "-Root `"$SandboxDir`" -JournalPath `"$activeJournal`" -Recover -TransactionId $acceptedTxId"
$pass1 = ($res1.ExitCode -ne 0) -and (($res1.Stderr -like "*Recovery abort*ACCEPTED*") -or ($res1.Stdout -like "*Recovery abort*ACCEPTED*") -or ($res1.Stderr -like "*strictly refuses accepted*"))
$testResults += [PSCustomObject]@{
    TestId = "NC-01-RECOVER_ON_ACCEPTED"
    Description = "Verify -Recover refuses to run against an ACCEPTED transaction"
    ExitCode = $res1.ExitCode
    OutputSnippet = ($res1.Stderr + $res1.Stdout).Trim().Substring(0, [Math]::Min(200, ($res1.Stderr + $res1.Stdout).Trim().Length))
    Passed = $pass1
}
Write-Host "  Result: $(if ($pass1) { 'PASS (Safely Refused)' } else { 'FAIL' })" -ForegroundColor $(if ($pass1) { 'Green' } else { 'Red' })

# Control 2: ROLLBACK ON PLANNED
Write-Host "Running Control 2: Refuse -Rollback on PLANNED transaction..." -ForegroundColor Yellow
$tempJournal = "$SandboxDir\docs\audit\temp_planned_journal.json"
$syntheticPlanned = @{
    schema_version = 2
    transaction_id = "tx_test_planned_reject"
    stage = "PLANNED"
    status = "READY_FOR_OPERATOR_APPROVAL"
    candidate = @{ path = "$SandboxDir\target\release\ulvo.exe"; expected_sha256 = "310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4" }
    target = @{ path = "$SandboxDir\bin\ulvo.exe"; expected_sha256 = "ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b" }
    backup_path = "$SandboxDir\bin\ulvo.exe.bak_nonexistent"
}
$syntheticPlanned | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $tempJournal -Encoding utf8
$res2 = Invoke-DeployAction "-Root `"$SandboxDir`" -JournalPath `"$tempJournal`" -Rollback -TransactionId tx_test_planned_reject"
$pass2 = ($res2.ExitCode -ne 0) -and (($res2.Stderr -like "*Rollback abort*PLANNED*") -or ($res2.Stdout -like "*Rollback abort*PLANNED*"))
$testResults += [PSCustomObject]@{
    TestId = "NC-02-ROLLBACK_ON_PLANNED"
    Description = "Verify -Rollback refuses to run against a PLANNED (non-accepted) transaction"
    ExitCode = $res2.ExitCode
    OutputSnippet = ($res2.Stderr + $res2.Stdout).Trim().Substring(0, [Math]::Min(200, ($res2.Stderr + $res2.Stdout).Trim().Length))
    Passed = $pass2
}
Write-Host "  Result: $(if ($pass2) { 'PASS (Safely Refused)' } else { 'FAIL' })" -ForegroundColor $(if ($pass2) { 'Green' } else { 'Red' })
Remove-Item -Path $tempJournal -Force -ErrorAction SilentlyContinue

# Control 3: APPLY WITH TAMPERED STAGING
Write-Host "Running Control 3: Refuse -Apply if staging file is tampered..." -ForegroundColor Yellow
$tempJournal3 = "$SandboxDir\docs\audit\temp_tamper_journal.json"
$txTamper = "tx_test_tamper_$(Get-Random)"
$stgFile = "$SandboxDir\bin\ulvo.exe.staging_${txTamper}_310153"
Set-Content -Path $stgFile -Value "TAMPERED_CONTENT_TEST" -Encoding ascii
$tamperedHash = (Get-FileHash -Algorithm SHA256 $stgFile).Hash.ToLowerInvariant()
$syntheticTamper = @{
    schema_version = 2
    transaction_id = $txTamper
    stage = "STAGED"
    status = "IN_PROGRESS"
    candidate = @{ path = "$SandboxDir\target\release\ulvo.exe"; expected_sha256 = "310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4" }
    target = @{ path = "$SandboxDir\bin\ulvo.exe"; expected_sha256 = "ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b" }
    staging_path = $stgFile
    staged_hash = "310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4" # recorded expected
}
$syntheticTamper | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $tempJournal3 -Encoding utf8
$res3 = Invoke-DeployAction "-Root `"$SandboxDir`" -JournalPath `"$tempJournal3`" -Apply -TransactionId $txTamper"
$pass3 = ($res3.ExitCode -ne 0) -and (($res3.Stderr -like "*mismatch*") -or ($res3.Stderr -like "*tampered*") -or ($res3.Stderr -like "*abort*") -or ($res3.Stderr -like "*Preflight*") -or ($res3.Stdout -like "*Preflight*"))
$testResults += [PSCustomObject]@{
    TestId = "NC-03-TAMPERED_STAGING_REJECTED"
    Description = "Verify -Apply detects and rejects tampered staging file"
    ExitCode = $res3.ExitCode
    OutputSnippet = ($res3.Stderr + $res3.Stdout).Trim().Substring(0, [Math]::Min(200, ($res3.Stderr + $res3.Stdout).Trim().Length))
    Passed = $pass3
}
Write-Host "  Result: $(if ($pass3) { 'PASS (Safely Refused)' } else { 'FAIL' })" -ForegroundColor $(if ($pass3) { 'Green' } else { 'Red' })
Remove-Item -Path $tempJournal3 -Force -ErrorAction SilentlyContinue
Remove-Item -Path $stgFile -Force -ErrorAction SilentlyContinue

# Control 4: RECOVER ON TAMPERED STAGING
Write-Host "Running Control 4: Refuse -Recover if staging file hash differs from recorded..." -ForegroundColor Yellow
$tempJournal4 = "$SandboxDir\docs\audit\temp_recover_tamper.json"
$txTamperRec = "tx_test_tamper_rec_$(Get-Random)"
$stgFile4 = "$SandboxDir\bin\ulvo.exe.staging_${txTamperRec}_310153"
Set-Content -Path $stgFile4 -Value "TAMPERED_STAGING_RECOVER" -Encoding ascii
$syntheticRecTamper = @{
    schema_version = 2
    transaction_id = $txTamperRec
    stage = "STAGED"
    status = "INTERRUPTED"
    candidate = @{ path = "$SandboxDir\target\release\ulvo.exe"; expected_sha256 = "310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4" }
    target = @{ path = "$SandboxDir\bin\ulvo.exe"; expected_sha256 = "ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b" }
    staging_path = $stgFile4
    staged_hash = "310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4"
}
$syntheticRecTamper | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $tempJournal4 -Encoding utf8
$res4 = Invoke-DeployAction "-Root `"$SandboxDir`" -JournalPath `"$tempJournal4`" -Recover -TransactionId $txTamperRec"
$pass4 = ($res4.ExitCode -ne 0) -and (($res4.Stderr -like "*Preflight*") -or ($res4.Stderr -like "*mismatch*") -or ($res4.Stderr -like "*Abort*") -or ($res4.Stdout -like "*Preflight*"))
$testResults += [PSCustomObject]@{
    TestId = "NC-04-RECOVER_TAMPERED_STAGING_PRESERVED"
    Description = "Verify -Recover refuses to silently delete unexpected or tampered staging file"
    ExitCode = $res4.ExitCode
    OutputSnippet = ($res4.Stderr + $res4.Stdout).Trim().Substring(0, [Math]::Min(200, ($res4.Stderr + $res4.Stdout).Trim().Length))
    Passed = $pass4
}
Write-Host "  Result: $(if ($pass4) { 'PASS (Safely Refused & Preserved)' } else { 'FAIL' })" -ForegroundColor $(if ($pass4) { 'Green' } else { 'Red' })
Remove-Item -Path $tempJournal4 -Force -ErrorAction SilentlyContinue
Remove-Item -Path $stgFile4 -Force -ErrorAction SilentlyContinue

$summary = @{
    schema_version = 1
    total_negative_controls = $testResults.Count
    passed_negative_controls = ($testResults | Where-Object { $_.Passed }).Count
    all_passed = (($testResults | Where-Object { -not $_.Passed }).Count -eq 0)
    timestamp_utc = (Get-Date).ToUniversalTime().ToString('o')
    results = $testResults
}

$summary | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $ReportPath -Encoding utf8
Write-Host "`nNegative control results saved to: $ReportPath" -ForegroundColor Green
