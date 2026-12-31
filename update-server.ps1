#Requires -Version 5.1
[CmdletBinding()]
param(
    [string]$Server = $env:ARK_SERVER_DIR,
    [switch]$CheckOnly
)

$ErrorActionPreference = 'Stop'
$managed = Join-Path $PSScriptRoot 'arkserver'
if (-not $Server) { $Server = $managed }
$Server = (Get-Item -LiteralPath $Server).FullName.TrimEnd('\')
$steam = Join-Path $PSScriptRoot 'steamcmd\steamcmd.exe'
$manifest = Join-Path $Server 'steamapps\appmanifest_2430930.acf'

function Get-ServerInstallation {
    $app = Get-Content -Raw -LiteralPath $manifest
    if ($app -notmatch '"appid"\s*"2430930"' -or $app -notmatch '"buildid"\s*"([1-9]\d*)"') {
        throw "Cannot identify the dedicated server build in $manifest."
    }
    [pscustomobject]@{
        Build = [long]$Matches[1]
        Complete = $app -match '"StateFlags"\s*"4"'
    }
}

if ($Server -eq $managed -and (Test-Path -LiteralPath (Join-Path $PSScriptRoot 'steamcmd\arklab-download.pending'))) {
    throw 'Finish the interrupted installation first. See INSTALL.md.'
}
if (Get-Process -Name steamcmd -ErrorAction SilentlyContinue) {
    throw 'SteamCMD is already running. Wait for it to finish before retrying.'
}

$installed = Get-ServerInstallation
$info = & $steam '+@ShutdownOnFailedCommand' 1 +login anonymous +app_info_update 1 +app_info_print 2430930 +quit
# Other branches also have build IDs. Stay inside the public branch's own block.
if ($LASTEXITCODE -ne 0 -or ($info -join ' ') -notmatch '"public"\s*\{[^{}]*"buildid"\s*"([1-9]\d*)"') {
    throw 'SteamCMD could not verify the public build for app 2430930. Check the connection and SteamCMD logs.'
}
$public = [long]$Matches[1]
Write-Host "ARK dedicated server (2430930) - installed build $($installed.Build), public build $public."
if ($Server -ne $managed) {
    Write-Host "Comparison only. Leaving $Server untouched."
    return
}
if ($CheckOnly) { return }
if ($installed.Build -gt $public) {
    throw 'Steam reported an older build. Recheck the public branch before changing the local copy.'
}
if ($installed.Build -lt $public) {
    if (Get-Process -Name ArkAscendedServer -ErrorAction SilentlyContinue) {
        throw 'ARK is running. Leave it untouched and retry when the server is stopped.'
    }
    & $steam '+@ShutdownOnFailedCommand' 1 +force_install_dir $Server +login anonymous +app_update 2430930 +quit
    if ($LASTEXITCODE -ne 0) { throw "SteamCMD update failed with exit code $LASTEXITCODE." }
    $installed = Get-ServerInstallation
}

if (-not $installed.Complete) { throw "Steam reports an incomplete installation in $Server." }
if ($installed.Build -ne $public) {
    throw "Build mismatch. Installed $($installed.Build), expected $public."
}
Write-Host "Verified public build $public."
