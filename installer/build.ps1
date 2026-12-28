# Builds target\installer\MemForge-Setup-<version>.exe. Needs Inno Setup 6.
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)
$iscc = @(
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw 'Install Inno Setup 6 first: winget install JRSoftware.InnoSetup' }

cargo build --release --locked -p memforge-cli -p memforge-gui
if ($LASTEXITCODE) { throw 'The build failed.' }
$metadata = cargo metadata --no-deps --locked --format-version 1 | ConvertFrom-Json
$version = ($metadata.packages | Where-Object name -eq 'memforge-cli').version
New-Item -ItemType Directory -Force target\installer | Out-Null
$licenses = python scripts\third-party-licenses.py x86_64-pc-windows-msvc memforge-cli memforge-gui
if ($LASTEXITCODE) { throw 'The licenses of the dependencies cannot be listed.' }
$licenses | Set-Content target\installer\THIRD-PARTY.txt -Encoding utf8
& $iscc /Qp "/DVersion=$version" installer\memforge.iss
if ($LASTEXITCODE) { throw 'The installer cannot be built.' }
Get-Item "target\installer\MemForge-Setup-$version.exe"
