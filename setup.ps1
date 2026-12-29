#Requires -Version 5.1
[CmdletBinding()]
param([switch]$ResumeDownload)

$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT' -or -not [Environment]::Is64BitProcess) {
    throw 'Run setup from 64-bit PowerShell on Windows.'
}

function Install-SteamCmd {
    param([string]$Directory)
    $exe = Join-Path $Directory 'steamcmd.exe'
    if (Test-Path -LiteralPath $exe -PathType Leaf) {
        Write-Host 'Using the existing SteamCMD installation.'
        return
    }

    $download = Join-Path $Directory ([guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $download | Out-Null
    $zip = Join-Path $download 'steamcmd.zip'
    $bootstrap = Join-Path $download 'steamcmd.exe'
    Write-Host 'Downloading SteamCMD from Valve...'
    Invoke-WebRequest -UseBasicParsing -Uri 'https://steamcdn-a.akamaihd.net/client/installer/steamcmd.zip' -OutFile $zip
    Expand-Archive -LiteralPath $zip -DestinationPath $download
    $signature = Get-AuthenticodeSignature -LiteralPath $bootstrap
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '(^|, )O=Valve( Corp\.?)?(,|$)') {
        throw 'Could not verify the Valve signature on steamcmd.exe. Check the download before continuing.'
    }
    Move-Item -LiteralPath $bootstrap -Destination $exe
    Remove-Item -LiteralPath $zip
    Remove-Item -LiteralPath $download
}

Push-Location -LiteralPath $PSScriptRoot
try {
    foreach ($skill in 'ark-blueprints', 'ark-server-settings') {
        if (-not (Test-Path -LiteralPath ".\.agents\skills\$skill\SKILL.md" -PathType Leaf)) {
            throw "Missing $skill. Clone the complete ArkServerLab repository."
        }
    }

    Write-Host 'Building arklab with the locked Rust dependencies...'
    cargo build --release --locked --target-dir .\target
    if ($LASTEXITCODE -ne 0) { throw 'Build failed. Check the Rust and C++ prerequisites in INSTALL.md.' }
    foreach ($folder in 'bin', 'reports', 'steamcmd', 'arkserver') {
        New-Item -ItemType Directory -Path $folder -Force | Out-Null
    }
    $lab = Join-Path $PSScriptRoot 'bin\arklab.exe'
    Copy-Item -LiteralPath '.\target\release\arklab.exe' -Destination $lab -Force

    $steam = Join-Path $PSScriptRoot 'steamcmd'
    $server = Join-Path $PSScriptRoot 'arkserver'
    $pending = Join-Path $steam 'arklab-download.pending'
    $empty = -not (Get-ChildItem -LiteralPath $server -Force | Select-Object -First 1)
    if ($ResumeDownload -and -not (Test-Path -LiteralPath $pending -PathType Leaf)) {
        throw 'No interrupted ArkServerLab download to resume.'
    }
    if (-not $empty -and -not $ResumeDownload -and (Test-Path -LiteralPath $pending)) {
        throw 'An earlier server download did not finish. See -ResumeDownload in INSTALL.md.'
    }

    Install-SteamCmd -Directory $steam
    if ($empty -or $ResumeDownload) {
        Write-Host "Installing ARK Survival Ascended Dedicated Server (2430930) in $server..."
        New-Item -ItemType File -Path $pending -Force | Out-Null
        Push-Location -LiteralPath $steam
        try {
            & '.\steamcmd.exe' +force_install_dir $server +login anonymous +app_update 2430930 validate +quit
            if ($LASTEXITCODE -ne 0) {
                throw "SteamCMD exited with code $LASTEXITCODE. See -ResumeDownload in INSTALL.md."
            }
        } finally {
            Pop-Location
        }
    } else {
        Write-Host 'Reusing the existing server files without running SteamCMD.'
    }

    $paks = Join-Path $server 'ShooterGame\Content\Paks'
    foreach ($file in 'global.utoc', 'global.ucas') {
        if (-not (Test-Path -LiteralPath (Join-Path $paks $file) -PathType Leaf)) {
            throw "Missing $paks\$file. Check the installation before continuing."
        }
    }

    $samples = @(
        'Gacha_Character_BP', 'DT_DayCycle', 'Rex_Character_BP', 'Dodo_Character_BP',
        'PrimalItemConsumable_GachaPod', 'Argent_Character_BP', 'DinoSettings_Gacha'
    )
    $report = & $lab --server $server --json check @samples
    if ($LASTEXITCODE -ne 0) {
        if ($report) { ($report | ConvertFrom-Json).issues | Write-Warning }
        throw 'Server check failed or returned partial results. The baseline was not changed.'
    }
    $result = $report | ConvertFrom-Json
    if ($result.checks.Count -ne $samples.Count -or $result.issues.Count -ne 0) {
        throw 'Incomplete package check. The baseline was not changed.'
    }
    if ($empty -or $ResumeDownload) {
        Remove-Item -LiteralPath $pending
    }
    $baseline = '.\reports\baseline.json'
    if (-not (Test-Path -LiteralPath $baseline)) {
        $report | Out-File -LiteralPath $baseline -Encoding utf8 -NoClobber
        Write-Host "Created $baseline"
    }
    Write-Host "Verified $($result.checks.Count) packages out of $($result.catalog_count) indexed."
    Write-Host "Ready to use both project skills in $PSScriptRoot"
} finally {
    Pop-Location
}
