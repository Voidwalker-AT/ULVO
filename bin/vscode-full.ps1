<#
.SYNOPSIS
    Launches Visual Studio Code in Full Mode (standard extensions enabled).
.DESCRIPTION
    Launches VS Code with normal extension availability.
    Preserves all extensions, settings, user profiles, and themes.
    Resolves the VS Code executable dynamically and handles running instances.
.EXAMPLE
    vscode-full .
    vscode-full E:\Workspace\Active\ULVO
#>
[CmdletBinding()]
param(
    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]]$ForwardArgs
)

$LauncherScript = Join-Path $PSScriptRoot "..\scripts\vscode_launcher.py"
& python $LauncherScript --mode full @ForwardArgs
exit $LASTEXITCODE
