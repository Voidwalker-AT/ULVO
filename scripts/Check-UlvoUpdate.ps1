<#
.SYNOPSIS
Check official release metadata. Never downloads, installs or replaces binaries.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][ValidateSet('stable','beta')][string]$Channel,
    [string]$InstalledVersion,
    [ValidatePattern('^v[0-9]+\.[0-9]+\.[0-9]+(?:-[A-Za-z0-9.-]+)?$')][string]$Version
)
$ErrorActionPreference='Stop'
[Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12
$base='https://api.github.com/repos/Voidwalker-AT/ULVO/releases'
$headers=@{'Accept'='application/vnd.github+json';'User-Agent'='ULVO-release-check'}
if ($Version) { $endpoint="$base/tags/$Version" }
elseif ($Channel -eq 'stable') { $endpoint="$base/latest" }
else { $endpoint="$base`?per_page=30" }
try { $response=Invoke-RestMethod -Uri $endpoint -Headers $headers -TimeoutSec 20 }
catch { throw "Release check failed; no installation changed: $($_.Exception.Message)" }
if ($Version -or $Channel -eq 'stable') { $release=$response }
else { $release=@($response | Where-Object { !$_.draft -and $_.prerelease } | Select-Object -First 1) | Select-Object -First 1 }
if (!$release) { throw 'No matching published release in the bounded response; no installation changed' }
if ($release.draft -or ($Channel -eq 'stable' -and $release.prerelease) -or ($Channel -eq 'beta' -and !$release.prerelease)) { throw 'Release does not match the selected channel' }
if ($release.tag_name -notmatch '^v[0-9]+\.[0-9]+\.[0-9]+(?:-[A-Za-z0-9.-]+)?$') { throw 'Unexpected release tag' }
$asset=@($release.assets | Where-Object { $_.name -eq ('ulvo-'+$release.tag_name+'-windows-x64-portable.zip') })
if ($asset.Count -ne 1) { throw 'No unambiguous Windows x64 portable asset; no installation changed' }
$expectedUrl='https://github.com/Voidwalker-AT/ULVO/releases/download/'+$release.tag_name+'/'+$asset[0].name
if ($asset[0].browser_download_url -cne $expectedUrl -or $asset[0].digest -notmatch '^sha256:[a-f0-9]{64}$') { throw 'Versioned URL or SHA-256 metadata missing; no installation changed' }
@{schema_version=1;channel=$Channel;installed_version=$InstalledVersion;available_tag=$release.tag_name;version_comparison='NOT_PERFORMED: development binaries do not identify their beta tag';url=$expectedUrl;sha256=$asset[0].digest.Substring(7);artifact_downloaded=$false;artifact_verified=$false;installation_changed=$false;apply_supported=$false;legal_review='Separate human acceptance required'} | ConvertTo-Json
