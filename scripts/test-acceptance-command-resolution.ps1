<#
.SYNOPSIS
Executable regression for acceptance helper binding, streams and exit handling.
.DESCRIPTION
Use a fresh marked fixture with the frozen candidate pair. Built-in aliases are
observed, never changed. -InjectCollision creates only a new process-local alias
for the new helper name and requires the audit to reject it before invocation.
#>
param([string]$AcceptanceScript,[string]$Installation,[string]$EvidenceDirectory,
    [string]$PythonExecutable,[switch]$InjectCollision,[switch]$UnexpectedExit,
    [ValidateSet('Invoke-UlvoCliAcceptance','Get-UlvoAcceptancePathKey','Assert-UlvoAcceptanceCommandResolution')]
    [string]$CollisionHelper='Invoke-UlvoCliAcceptance')
$ErrorActionPreference='Stop'
# Complete standard module autoload before taking the alias baseline. Importing
# these modules may add their aliases; the harness must preserve the resulting
# built-in table exactly, rather than changing/removing aliases to make tests pass.
Import-Module Microsoft.PowerShell.Management,Microsoft.PowerShell.Utility -ErrorAction Stop
$aliasesBefore=@(Get-Alias|Sort-Object Name|Select-Object Name,Definition)|ConvertTo-Json -Compress
if(Test-Path -LiteralPath $EvidenceDirectory){throw 'Existing regression evidence is preserved'}
[void](New-Item -ItemType Directory -Path $EvidenceDirectory)
$sentinel=Join-Path $Installation 'unrelated-preservation.txt'
$sentinelBefore=[IO.File]::ReadAllBytes($sentinel)
. $AcceptanceScript -Root $Installation -Output $EvidenceDirectory -Python $PythonExecutable -Fixture -LibraryOnly
$script:UlvoAcceptanceExecutable=Join-Path $Installation 'bin/ulvo.exe'
if($InjectCollision){
    # This new alias exists only in this negative-control process. cli and other
    # built-in aliases are not modified, removed, or executed.
    if(Get-Alias -Name $CollisionHelper -ErrorAction SilentlyContinue){throw 'Never replace a pre-existing alias in the regression'}
    New-Alias -Name $CollisionHelper -Value Clear-Item -Scope Script
    try{
        [void](& (Get-Command Assert-UlvoAcceptanceCommandResolution -CommandType Function) -ReportPath (Join-Path $EvidenceDirectory 'collision-audit.json'))
        throw 'Negative control was not detected'
    }catch{
        if($_.Exception.Message -notlike 'Acceptance helper command collision/binding failure:*'){throw}
        @{passed=$true;collision_helper=$CollisionHelper;injected_alias_rejected=$true;executable_invoked=$false;clear_item_invoked=$false}|
            ConvertTo-Json|Set-Content -LiteralPath (Join-Path $EvidenceDirectory 'result.json') -Encoding utf8
        exit 0
    }
}
[void](Assert-UlvoAcceptanceCommandResolution -ReportPath (Join-Path $EvidenceDirectory 'command-audit.json'))
$resolved=Get-Command Invoke-UlvoCliAcceptance -All
if($resolved.Count -ne 1 -or $resolved.CommandType -ne 'Function'){throw 'Wrong helper resolution'}
if($UnexpectedExit){
    try{
        [void](Invoke-UlvoCliAcceptance -Label 'unexpected-exit' -Words @('--no-color','__ulvo_acceptance_unknown_command') -Cwd $Installation)
        throw 'Unexpected native exit was swallowed'
    }catch{
        if(!$_.Exception.Data.Contains('NativeExitCode')){throw}
        $nativeCode=[int]$_.Exception.Data['NativeExitCode']
        @{observed_native_exit=$nativeCode;propagated=$true}|ConvertTo-Json|
            Set-Content -LiteralPath (Join-Path $EvidenceDirectory 'exit-result.json') -Encoding utf8
        exit $nativeCode
    }
}
$trace=Join-Path $EvidenceDirectory 'invocation-discovery.txt'
$version=Trace-Command -Name CommandDiscovery -FilePath $trace -Expression {
    Invoke-UlvoCliAcceptance -Label 'real-cli-version' -Words @('--version') -Cwd $Installation
}
if($version.exit -ne 0 -or $version.stdout.Trim() -cne 'ulvo 1.2.0' -or $version.stderr){throw 'Real CLI output mismatch'}
$json=Invoke-UlvoCliAcceptance -Label 'real-cli-json' -Words @('--json') -Cwd $Installation -Json
if($json.schema_version -ne 1 -or !$json.vault_exists){throw 'Real CLI JSON mismatch'}
$invalid=Invoke-UlvoCliAcceptance -Label 'real-cli-invalid' -Words @('--no-color','__ulvo_acceptance_unknown_command') -Cwd $Installation -Expected 2
if($invalid.exit -ne 2 -or !$invalid.stderr -or $invalid.stdout){throw 'Native CLI error stream/exit mismatch'}
# A separate executable gives simultaneous independent stdout/stderr markers.
$code="import sys; print('native-stdout-marker'); print('native-stderr-marker',file=sys.stderr); raise SystemExit(7)"
$streams=Invoke-UlvoNativeAcceptance -Label 'both-native-streams' -Executable $PythonExecutable -Words @('-B','-c',$code) -Cwd $Installation -Expected 7
if($streams.exit -ne 7 -or $streams.stdout.Trim() -cne 'native-stdout-marker' -or $streams.stderr.Trim() -cne 'native-stderr-marker'){throw 'Native stream preservation failed'}
$sentinelAfter=[IO.File]::ReadAllBytes($sentinel)
if([Convert]::ToBase64String($sentinelBefore) -cne [Convert]::ToBase64String($sentinelAfter)){throw 'Unrelated fixture file modified'}
$aliasesAfter=@(Get-Alias|Sort-Object Name|Select-Object Name,Definition)|ConvertTo-Json -Compress
@{before=$aliasesBefore;after=$aliasesAfter}|ConvertTo-Json|
    Set-Content -LiteralPath (Join-Path $EvidenceDirectory 'alias-tables.json') -Encoding utf8
if($aliasesBefore -cne $aliasesAfter){throw 'Built-in alias table changed'}
$events=Get-Content -LiteralPath $trace -Raw
if($events -match 'Looking up command: Clear-Item(?:\s|\r|\n|$)'){throw 'Clear-Item discovery during helper invocation'}
@{passed=$true;intended_function=$true;expected_parameters=$true;actual_cli_version_and_json=$true;
    cli_stderr_and_exit2=$true;simultaneous_native_streams_and_exit7=$true;aliases_unchanged=$true;
    unrelated_file_preserved=$true;clear_item_discovered_during_invocation=$false;
    scope='Real frozen CLI and existing Python inside an owned fixture; no installed entrypoint invoked'}|
    ConvertTo-Json -Depth 6|Set-Content -LiteralPath (Join-Path $EvidenceDirectory 'result.json') -Encoding utf8
