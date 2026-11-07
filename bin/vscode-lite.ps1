<#
.SYNOPSIS
    Launches Visual Studio Code in Lightweight Mode (extensions disabled).
.DESCRIPTION
    Launches VS Code with '--disable-extensions --new-window'.
    Preserves all extensions, settings, user profiles, and themes.
    Resolves the VS Code executable dynamically and handles running instances.
.EXAMPLE
    vscode-lite .
    vscode-lite E:\Workspace\Active\ULVO
#>
[CmdletBinding()]
param(
    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]]$ForwardArgs
)

$LauncherScript = Join-Path $PSScriptRoot "..\scripts\vscode_launcher.py"
& python $LauncherScript --mode lite @ForwardArgs
exit $LASTEXITCODE
