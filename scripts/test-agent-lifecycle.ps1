<#
.SYNOPSIS
Run the isolated Windows lifecycle security harness. Never targets the live vault.
.DESCRIPTION
Python must already provide psutil. Build the matched pair and owned fault fixture
as described in docs/AGENT_LIFECYCLE.md. No dependencies are installed here.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][string]$Python,
    [Parameter(Mandatory=$true)][string]$Cli,
    [Parameter(Mandatory=$true)][string]$Agent,
    [Parameter(Mandatory=$true)][string]$LegacyAgent,
    [Parameter(Mandatory=$true)][string]$FaultHelper,
    [Parameter(Mandatory=$true)][string]$EvidenceDirectory
)
$ErrorActionPreference = 'Stop'
foreach ($inputFile in @($Python, $Cli, $Agent, $LegacyAgent, $FaultHelper)) {
    if (-not (Test-Path -LiteralPath $inputFile -PathType Leaf)) { throw "Missing harness input: $inputFile" }
}
if (Test-Path -LiteralPath $EvidenceDirectory) { throw 'Use a fresh evidence directory; existing evidence is preserved.' }
& $Python -B (Join-Path $PSScriptRoot 'test-agent-lifecycle.py') --cli $Cli --agent $Agent --legacy-agent $LegacyAgent --fault-helper $FaultHelper --out $EvidenceDirectory
if ($LASTEXITCODE -ne 0) { throw "Isolated lifecycle qualification failed with exit code $LASTEXITCODE" }
