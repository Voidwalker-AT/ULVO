<#
.SYNOPSIS
    Displays current Visual Studio Code persistent mode and extension configuration.
.DESCRIPTION
    Inspects persistent mode state, registry HKCU\Environment, effective extensions root,
    count of available extensions, and running Code.exe instances.
.EXAMPLE
    vscode-status
#>
[CmdletBinding()]
param(
    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]]$ForwardArgs
)

$ManagerScript = Join-Path $PSScriptRoot "..\scripts\vscode_mode_manager.py"
& python $ManagerScript status @ForwardArgs
exit $LASTEXITCODE
