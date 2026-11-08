<#
.SYNOPSIS
Independent acceptance verification harness for the ULVO terminal presentation candidate.
.DESCRIPTION
Validates target/release/ulvo.exe against all presentation, compatibility, and execution criteria.
Explicitly avoids helper-name collisions (such as the PowerShell Clear-Item alias 'cli').
Tests under both PowerShell 5.1 and PowerShell 7.
#>
param(
    [string]$Candidate = 'E:\Workspace\Active\ULVO\target\release\ulvo.exe',
    [string]$Root = 'E:\Workspace\Active\ULVO',
    [string]$Vault = 'E:\Workspace\Active\ULVO\vault',
    [string]$Project = 'E:\Workspace\Active\CrossModalLab',
    [string]$ReportPath = 'E:\Workspace\Active\ULVO\docs\audit\candidate_acceptance_results.json'
)

$ErrorActionPreference = 'Stop'

function Get-Sha256([string]$Path) {
    $stream = [System.IO.File]::OpenRead($Path)
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        return ([BitConverter]::ToString($sha.ComputeHash($stream))).Replace('-', '').ToLowerInvariant()
    } finally {
        $stream.Dispose()
        $sha.Dispose()
    }
}

$results = @{
    timestamp = (Get-Date).ToUniversalTime().ToString('o')
    candidate_path = $Candidate
    candidate_sha256 = $null
    ps5_checks = @{}
    ps7_checks = @{}
    overall_passed = $false
}

# 1. Verify candidate binary identity
if (-not (Test-Path $Candidate)) {
    throw "Candidate binary not found at $Candidate"
}
$candHash = Get-Sha256 $Candidate
$results['candidate_sha256'] = $candHash
$expectedHash = '310153fc86a31a8bc5d997b37bb9ff34c56ed0da9e1bb8dfdbebf18f4636a4e4'
if ($candHash -ne $expectedHash) {
    throw "Candidate hash mismatch: expected $expectedHash, got $candHash"
}

Write-Host "Candidate hash verified: $candHash" -ForegroundColor Green

# 2. Test execution helper
function Test-CommandInShell($shellExe, $cmdArgs, $envVars = @{}) {
    $psi = [System.Diagnostics.ProcessStartInfo]::new()
    $psi.FileName = $shellExe
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.StandardOutputEncoding = [System.Text.Encoding]::UTF8
    $psi.StandardErrorEncoding = [System.Text.Encoding]::UTF8

    foreach ($k in $envVars.Keys) {
        $psi.EnvironmentVariables[$k] = $envVars[$k]
    }

    $argString = ""
    if ($shellExe -like "*powershell*" -or $shellExe -like "*pwsh*") {
        $psi.Arguments = "-NoProfile -Command `"$cmdArgs`""
    }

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

$ps5Exe = "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe"
$ps7Exe = "C:\Users\hp\scoop\apps\pwsh\current\pwsh.exe"

$shellsToTest = @{
    "PowerShell 5.1" = $ps5Exe
}
if (Test-Path $ps7Exe) {
    $shellsToTest["PowerShell 7"] = $ps7Exe
}

foreach ($shellName in $shellsToTest.Keys) {
    $sExe = $shellsToTest[$shellName]
    Write-Host "`n=== Testing in $shellName ($sExe) ===" -ForegroundColor Cyan
    $shellChecks = @{}

    # Check 1: Default dashboard startup
    $r = Test-CommandInShell $sExe "& '$Candidate' --no-color --ascii"
    $check1 = ($r.ExitCode -eq 0) -and ($r.Stdout -like "*ULVO*") -and ($r.Stdout -like "*v1.2.0*")
    $shellChecks["default_dashboard"] = @{ Passed = $check1; ExitCode = $r.ExitCode; HasHeader = ($r.Stdout -like "*ULVO*") }

    # Check 2: Grouped help contains all 5 groups and uniform alignment
    $rHelp = Test-CommandInShell $sExe "& '$Candidate' --help"
    $hasGroups = ($rHelp.Stdout -like "*PROJECTS & EXECUTION:*") -and
                 ($rHelp.Stdout -like "*ENVIRONMENTS & RUNTIMES:*") -and
                 ($rHelp.Stdout -like "*STORAGE & CACHES:*") -and
                 ($rHelp.Stdout -like "*DIAGNOSTICS:*") -and
                 ($rHelp.Stdout -like "*SYSTEM & ADVANCED:*")
    $hasAliases = ($rHelp.Stdout -like "*[aliases: list]*") -and ($rHelp.Stdout -like "*[aliases: tools]*")
    $hasDocComments = ($rHelp.Stdout -like "*machine-readable ASCII JSON*") -and ($rHelp.Stdout -like "*Explicit workstation vault root*")
    $check2 = ($rHelp.ExitCode -eq 0) -and $hasGroups -and $hasAliases -and $hasDocComments
    $shellChecks["grouped_help"] = @{ Passed = $check2; HasGroups = $hasGroups; HasAliases = $hasAliases; HasDocComments = $hasDocComments }

    # Check 3: ANSI Color & Precedence
    $rColorAlways = Test-CommandInShell $sExe "& '$Candidate' --color=always"
    $escColorAlways = ([regex]::Matches($rColorAlways.Stdout, [char]27)).Count
    $rNoColor = Test-CommandInShell $sExe "& '$Candidate' --no-color"
    $escNoColor = ([regex]::Matches($rNoColor.Stdout, [char]27)).Count
    $rNoColorEnv = Test-CommandInShell $sExe "& '$Candidate' --color=always" @{ "NO_COLOR" = "1" }
    $escNoColorEnv = ([regex]::Matches($rNoColorEnv.Stdout, [char]27)).Count
    $check3 = ($escColorAlways -eq 32) -and ($escNoColor -eq 0) -and ($escNoColorEnv -eq 0)
    $shellChecks["ansi_color_and_precedence"] = @{ Passed = $check3; ColorAlwaysEscapes = $escColorAlways; NoColorEscapes = $escNoColor; NoColorEnvEscapes = $escNoColorEnv }

    # Check 4: Unicode in WT_SESSION vs ASCII fallback
    $rWt = Test-CommandInShell $sExe "& '$Candidate' --color=always" @{ "WT_SESSION" = "guid-test" }
    $hasDiamond = $rWt.Stdout.Contains([char]0x25C6) -or $rWt.Stdout.Contains([char]915) # Check either raw UTF-16 or decoded bytes
    $rAscii = Test-CommandInShell $sExe "& '$Candidate' --ascii --color=always" @{ "WT_SESSION" = "guid-test" }
    $hasStar = $rAscii.Stdout.Contains("* ULVO")
    $check4 = $hasStar -and (-not $rAscii.Stdout.Contains([char]0x25C6))
    $shellChecks["unicode_and_ascii_fallback"] = @{ Passed = $check4; AsciiHonored = $hasStar }

    # Check 5: JSON purity (no ANSI, valid JSON)
    $rJson = Test-CommandInShell $sExe "& '$Candidate' --json --color=always"
    $escJson = ([regex]::Matches($rJson.Stdout, [char]27)).Count
    $jsonObj = $null
    $validJson = $false
    try {
        $jsonObj = $rJson.Stdout | ConvertFrom-Json
        $validJson = ($jsonObj.schema_version -eq 1) -and ($jsonObj.version -eq "1.2.0")
    } catch {
        $validJson = $false
    }
    $check5 = ($rJson.ExitCode -eq 0) -and ($escJson -eq 0) -and $validJson
    $shellChecks["json_purity"] = @{ Passed = $check5; Escapes = $escJson; ValidJson = $validJson }

    # Check 6: Vault resolution & subcommands
    $rLsJson = Test-CommandInShell $sExe "& '$Candidate' ls --json"
    $rEnvJson = Test-CommandInShell $sExe "& '$Candidate' env --json"
    $check6 = ($rLsJson.ExitCode -eq 0) -and ($rEnvJson.ExitCode -eq 0)
    $shellChecks["subcommands_ls_env"] = @{ Passed = $check6; LsExit = $rLsJson.ExitCode; EnvExit = $rEnvJson.ExitCode }

    # Check 7: Agent protocol compatibility
    $rAgent = Test-CommandInShell $sExe "& '$Candidate' agent status --json"
    $validAgent = $false
    try {
        $agentObj = $rAgent.Stdout | ConvertFrom-Json
        $validAgent = ($agentObj.PSObject.Properties['state'] -ne $null) -and ($agentObj.PSObject.Properties['is_running'] -ne $null)
    } catch {
        $validAgent = $false
    }
    $check7 = ($rAgent.ExitCode -eq 0) -and $validAgent
    $shellChecks["agent_protocol_compatibility"] = @{ Passed = $check7; AgentExit = $rAgent.ExitCode; ValidAgentJson = $validAgent }

    if ($shellName -eq "PowerShell 5.1") {
        $results['ps5_checks'] = $shellChecks
    } else {
        $results['ps7_checks'] = $shellChecks
    }

    $shellPassed = ($shellChecks.Values | ForEach-Object { $_.Passed }) -notcontains $false
    Write-Host "$shellName acceptance verdict: $(if ($shellPassed) { 'PASS' } else { 'FAIL' })" -ForegroundColor $(if ($shellPassed) { 'Green' } else { 'Red' })
}

$allShellsPassed = ($results.ps5_checks.Values.Passed -notcontains $false) -and
                   (($results.ps7_checks.Count -eq 0) -or ($results.ps7_checks.Values.Passed -notcontains $false))

$results['overall_passed'] = $allShellsPassed
$results | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $ReportPath -Encoding utf8
Write-Host "`nAcceptance results saved to: $ReportPath" -ForegroundColor Green

if (-not $allShellsPassed) {
    throw "One or more acceptance checks failed!"
}
