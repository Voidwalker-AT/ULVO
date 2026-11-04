<#
.SYNOPSIS
Expose the portable native CLI through an owned same-volume hardlink.
Never edits PATH, profiles, registry settings or the vault. Cross-volume copies
and updates are refused; choose a command directory on the executable's volume.
#>
[CmdletBinding(DefaultParameterSetName='Register')]
param(
    [Parameter(Mandatory=$true,ParameterSetName='Register')][string]$ExecutablePath,
    [Parameter(Mandatory=$true,ParameterSetName='Register')][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$ExpectedSha256,
    [Parameter(Mandatory=$true)][string]$CommandDirectory,
    [Parameter(Mandatory=$true,ParameterSetName='Remove')][switch]$Remove
)
$ErrorActionPreference='Stop'
trap { [Console]::Error.WriteLine($_.Exception.Message); exit 1 }
function Assert-NoLinks([string]$Path) {
    $item=$Path
    while ($item) {
        if (Test-Path -LiteralPath $item) {
            if ((Get-Item -Force -LiteralPath $item).Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Reparse points are not accepted: $item" }
        }
        $parent=Split-Path -Parent $item
        if ($parent -eq $item) { break }
        $item=$parent
    }
}
$dir=[IO.Path]::GetFullPath($CommandDirectory)
Assert-NoLinks $dir
$command=Join-Path $dir 'ulvo.exe'
$receipt=Join-Path $dir 'ulvo-command.json'
if ($Remove) {
    if (!(Test-Path -LiteralPath $receipt -PathType Leaf)) { throw 'No ULVO ownership receipt; refusing removal' }
    Assert-NoLinks $receipt
    Assert-NoLinks $command
    $owned=Get-Content -Raw -LiteralPath $receipt | ConvertFrom-Json
    if ($owned.schema_version -ne 1 -or $owned.owner -ne 'ULVO native command link') { throw 'Invalid ownership receipt' }
    if (!(Test-Path -LiteralPath $command -PathType Leaf) -or (Get-FileHash -LiteralPath $command -Algorithm SHA256).Hash -ne $owned.executable_sha256) { throw 'Command changed or missing; refusing removal' }
    if ([IO.Path]::GetFullPath($owned.executable) -eq $command) { throw 'Refusing to remove the source executable' }
    Remove-Item -LiteralPath $command
    Remove-Item -LiteralPath $receipt
    Write-Output 'Removed owned command link; source executable, vault and PATH preserved.'
    return
}
$exe=[IO.Path]::GetFullPath($ExecutablePath)
Assert-NoLinks $exe
if (!(Test-Path -LiteralPath $exe -PathType Leaf) -or [IO.Path]::GetExtension($exe) -ne '.exe') { throw 'Native executable does not exist' }
if ($exe -eq $command) { throw 'Source and command path must differ' }
if ((Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash -ne $ExpectedSha256) { throw 'Executable SHA-256 mismatch' }
if ([IO.Path]::GetPathRoot($exe) -ne [IO.Path]::GetPathRoot($dir)) { throw 'Cross-volume registration refused; choose a command directory on the executable volume' }
if ((Test-Path -LiteralPath $command) -or (Test-Path -LiteralPath $receipt)) { throw 'Command already exists; refusing overwrite. Explicitly remove an owned registration first.' }
[IO.Directory]::CreateDirectory($dir) | Out-Null
New-Item -ItemType HardLink -Path $command -Target $exe -ErrorAction Stop | Out-Null
$data=@{schema_version=1;owner='ULVO native command link';executable=$exe;executable_sha256=$ExpectedSha256.ToLowerInvariant();update_policy='No in-place modification of hardlinked executable; unregister before applying an independently verified version'}
$bytes=[Text.Encoding]::UTF8.GetBytes(($data | ConvertTo-Json))
$stream=[IO.File]::Open($receipt,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
try { $stream.Write($bytes,0,$bytes.Length) } finally { $stream.Dispose() }
Write-Output "Registered native command $command without a runtime wrapper or payload copy. No PATH or profile was changed."
