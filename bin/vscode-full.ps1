<#
.SYNOPSIS
    Persistently restores Visual Studio Code to Full Development Mode (all extensions enabled).
.DESCRIPTION
    Restores default VS Code extension loading so that ordinary shortcut launches
    (Desktop, Start menu, Taskbar) open with all installed extensions.
    Does NOT launch VS Code.
    Preserves all extensions, settings, user profiles, and themes.
.EXAMPLE
    vscode-full
#>
[CmdletBinding()]
param(
    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]]$ForwardArgs
)

$ManagerScript = Join-Path $PSScriptRoot "..\scripts\vscode_mode_manager.py"
& python $ManagerScript full @ForwardArgs
exit $LASTEXITCODE
