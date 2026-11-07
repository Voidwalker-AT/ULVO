<#
.SYNOPSIS
    Persistently sets Visual Studio Code to Lightweight Mode (extensions disabled).
.DESCRIPTION
    Configures VS Code via HKCU\Environment (VSCODE_EXTENSIONS) to point to an empty
    extension directory so that ordinary shortcut launches (Desktop, Start menu, Taskbar)
    open in lightweight mode.
    Does NOT launch VS Code.
    Preserves all extensions, settings, user profiles, and themes.
.EXAMPLE
    vscode-lite
#>
[CmdletBinding()]
param(
    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]]$ForwardArgs
)

$ManagerScript = Join-Path $PSScriptRoot "..\scripts\vscode_mode_manager.py"
& python $ManagerScript lite @ForwardArgs
exit $LASTEXITCODE
