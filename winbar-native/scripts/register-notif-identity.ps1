<#
.SYNOPSIS
  Registers WinBar's sparse MSIX package identity locally so Windows 11 enables
  the one-time UserNotificationListener permission prompt.

.NOTES
  Requires a signed sparse MSIX built from res\AppxManifest.xml (or Developer Mode
  with `Add-AppxPackage -Register ... -ExternalLocation <folder>`).
  This script does NOT silently modify system certificates or security policy.
#>
param(
    [string]$ExternalLocation = (Join-Path $PSScriptRoot '..\target\release'),
    [string]$PackagePath = ''
)

$ErrorActionPreference = 'Stop'
$ResolvedExternal = (Resolve-Path -LiteralPath $ExternalLocation).Path
$ManifestPath = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\res\AppxManifest.xml')).Path

if (-not (Test-Path -LiteralPath (Join-Path $ResolvedExternal 'winbar-native.exe'))) {
    throw "winbar-native.exe not found in: $ResolvedExternal"
}

if ($PackagePath -ne '') {
    $ResolvedPkg = (Resolve-Path -LiteralPath $PackagePath).Path
    Write-Host "Registering signed sparse MSIX: $ResolvedPkg"
    Add-AppxPackage -Path $ResolvedPkg -ExternalLocation $ResolvedExternal
} else {
    Write-Host "Registering sparse manifest (requires Developer Mode): $ManifestPath"
    Add-AppxPackage -Register $ManifestPath -ExternalLocation $ResolvedExternal
}

Write-Host "Done. Restart WinBar to trigger the one-time Windows notification permission prompt."

