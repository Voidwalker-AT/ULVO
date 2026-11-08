$ErrorActionPreference = 'Stop'
$Root = 'E:\Workspace\Active\ULVO'
$Bin = Join-Path $Root 'bin'
$TargetCli = Join-Path $Bin 'ulvo.exe'
$TargetAgent = Join-Path $Bin 'ulvo-agent.exe'
$CandCli = Join-Path $Root 'target/release/ulvo.exe'
$CandAgent = Join-Path $Root 'target/release/ulvo-agent.exe'

$ExpectedOldCliHash = '9542dc0cec3e4a7b6b928ee7525f4fb8f3feb88ef77acfcec71d230e7daf34c4'
$ExpectedOldAgentHash = '184da66d45ba80339f41ff55b191b9c1f821ea244a35b61a058da6af53c12848'
$ExpectedNewCliHash = 'ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b'
$ExpectedNewAgentHash = '41154819ab79ded350bc9aae93bf761001262efaf623614a25ee29a87fe88f00'

function Get-Hash($path) {
    $stream = [System.IO.File]::OpenRead($path)
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        return ([BitConverter]::ToString($sha.ComputeHash($stream))).Replace('-', '').ToLowerInvariant()
    } finally {
        $stream.Dispose()
        $sha.Dispose()
    }
}

# 1. Check no active processes
$procs = Get-Process *ulvo* -ErrorAction SilentlyContinue
if ($procs) {
    throw "Active ulvo processes detected: $($procs | Select-Object -ExpandProperty Id)"
}

# 2. Check candidate hashes
$actualCandCliHash = Get-Hash $CandCli
$actualCandAgentHash = Get-Hash $CandAgent
if ($actualCandCliHash -ne $ExpectedNewCliHash) {
    throw "Candidate CLI hash mismatch: expected $ExpectedNewCliHash, got $actualCandCliHash"
}
if ($actualCandAgentHash -ne $ExpectedNewAgentHash) {
    throw "Candidate Agent hash mismatch: expected $ExpectedNewAgentHash, got $actualCandAgentHash"
}

# 3. Check installed hashes
$actualOldCliHash = Get-Hash $TargetCli
$actualOldAgentHash = Get-Hash $TargetAgent
if ($actualOldCliHash -ne $ExpectedOldCliHash) {
    throw "Installed CLI hash mismatch: expected $ExpectedOldCliHash, got $actualOldCliHash"
}
if ($actualOldAgentHash -ne $ExpectedOldAgentHash) {
    throw "Installed Agent hash mismatch: expected $ExpectedOldAgentHash, got $actualOldAgentHash"
}

# 4. Create persistent rollback backups
$bakCli = Join-Path $Bin 'ulvo.exe.bak_20261024_9542dc'
$bakAgent = Join-Path $Bin 'ulvo-agent.exe.bak_20261024_184da6'
Copy-Item -LiteralPath $TargetCli -Destination $bakCli
Copy-Item -LiteralPath $TargetAgent -Destination $bakAgent

if ((Get-Hash $bakCli) -ne $ExpectedOldCliHash) {
    throw "Backup CLI hash mismatch"
}
if ((Get-Hash $bakAgent) -ne $ExpectedOldAgentHash) {
    throw "Backup Agent hash mismatch"
}

# 5. Staging files on the same volume (in bin/)
$stageCli = Join-Path $Bin 'ulvo.exe.staging_ae113b'
$stageAgent = Join-Path $Bin 'ulvo-agent.exe.staging_411548'
Copy-Item -LiteralPath $CandCli -Destination $stageCli
Copy-Item -LiteralPath $CandAgent -Destination $stageAgent

if ((Get-Hash $stageCli) -ne $ExpectedNewCliHash) {
    throw "Staged CLI hash mismatch"
}
if ((Get-Hash $stageAgent) -ne $ExpectedNewAgentHash) {
    throw "Staged Agent hash mismatch"
}

# 6. Windows-safe atomic replacement
$oldCli = Join-Path $Bin 'ulvo.exe.previous'
$oldAgent = Join-Path $Bin 'ulvo-agent.exe.previous'

if (Test-Path $oldCli) { Remove-Item $oldCli -Force }
if (Test-Path $oldAgent) { Remove-Item $oldAgent -Force }

Move-Item -LiteralPath $TargetCli -Destination $oldCli
Move-Item -LiteralPath $stageCli -Destination $TargetCli

Move-Item -LiteralPath $TargetAgent -Destination $oldAgent
Move-Item -LiteralPath $stageAgent -Destination $TargetAgent

# 7. Verify deployed hashes
$deployedCliHash = Get-Hash $TargetCli
$deployedAgentHash = Get-Hash $TargetAgent

if ($deployedCliHash -ne $ExpectedNewCliHash) {
    # Emergency rollback
    Move-Item -LiteralPath $oldCli -Destination $TargetCli -Force
    throw "Deployed CLI hash mismatch! Rolled back."
}
if ($deployedAgentHash -ne $ExpectedNewAgentHash) {
    # Emergency rollback
    Move-Item -LiteralPath $oldAgent -Destination $TargetAgent -Force
    throw "Deployed Agent hash mismatch! Rolled back."
}

Remove-Item $oldCli -Force
Remove-Item $oldAgent -Force

$journal = @{
    timestamp = [System.DateTime]::UtcNow.ToString("o")
    action = "COORDINATED_CLI_AGENT_DEPLOYMENT"
    status = "SUCCESS"
    target_cli = $TargetCli
    target_agent = $TargetAgent
    cli_before_hash = $actualOldCliHash
    agent_before_hash = $actualOldAgentHash
    cli_deployed_hash = $deployedCliHash
    agent_deployed_hash = $deployedAgentHash
    cli_backup = $bakCli
    agent_backup = $bakAgent
    source_commit = "0232a25"
    operator = "antigravity"
}

$journalPath = Join-Path $Root 'docs/audit/deployment_journal_20261108.json'
$journal | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $journalPath -Encoding utf8
Write-Output "Deployment succeeded and recorded to $journalPath"
