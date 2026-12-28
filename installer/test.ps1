# Installs and removes MemForge with the installer that build.ps1 made. This is
# for CI, since it would also remove a copy that you use.
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)
$folder = "$env:LOCALAPPDATA\Programs\MemForge"
if (Test-Path $folder) { throw 'MemForge is already installed.' }
function Get-UserPath { (Get-Item HKCU:\Environment).GetValue('Path', '', 'DoNotExpandEnvironmentNames') }
$before = Get-UserPath

$setup = Get-Item target\installer\MemForge-Setup-*.exe
Start-Process $setup.FullName -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES' -Wait
& "$folder\memforge.exe" --version
if ($LASTEXITCODE) { throw 'The installed program does not run.' }
if (-not (Test-Path "$folder\memforge-gui.exe")) { throw 'The window is missing.' }
if ((Get-UserPath) -split ';' -notcontains $folder) { throw 'The search path was not extended.' }

Start-Process "$folder\unins000.exe" -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES' -Wait
if (Test-Path "$folder\memforge.exe") { throw 'The program was not removed.' }
# An empty entry at the end, which means nothing, can get lost.
$after = Get-UserPath
if ($after.TrimEnd(';') -ne $before.TrimEnd(';')) {
    throw "The search path was not restored. Before: '$before' After: '$after'"
}
'The installer works.'
