<#
.SYNOPSIS
  Vérifie, teste et produit les fichiers distribuables d'Orbelo sous Windows.

.DESCRIPTION
  Prérequis développeur uniquement (jamais pour l'utilisateur final) :
  Rust stable (rustup) et les « Build Tools for Visual Studio » (C++).

  Produit dans dist\ :
    orbelo.exe                    l'application
    Orbelo-Setup-<version>.exe    installateur autonome (par utilisateur, hors ligne)
    Orbelo-<version>-portable.zip version portable
    SHA256SUMS.txt                empreintes des trois fichiers

  -Profiling : compile seulement orbelo.exe avec les symboles (WPR/WPA).
  -Sign      : signe orbelo.exe puis l'installateur avec scripts\sign.ps1
               (certificat fourni par l'utilisateur, voir ce script).

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\build.ps1
#>
param([switch]$Profiling, [switch]$Sign, [string]$CertThumbprint, [string]$PfxPath)

$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
function Run([string]$exe, [string[]]$argv) {
  & $exe @argv
  if ($LASTEXITCODE -ne 0) { throw "échec : $exe $($argv -join ' ')" }
}

Run cargo @('fmt', '--all', '--', '--check')
Run cargo @('clippy', '--release', '--all-targets', '--', '-D', 'warnings')
Run cargo @('test', '--release', '-p', 'radial-core', '-p', 'fileops', '-p', 'engines', '-p', 'settings', '-p', 'install', '-p', 'setup', '-p', 'xtask')

if ($Profiling) {
  Run cargo @('build', '--profile', 'profiling', '-p', 'orbelo')
  "{0} : {1:N0} octets" -f 'target\profiling\orbelo.exe', (Get-Item 'target\profiling\orbelo.exe').Length
  return
}

if ($Sign) {
  # Signer orbelo.exe avant qu'il soit embarqué dans l'installateur.
  Run cargo @('build', '--release', '-p', 'orbelo', '--target', 'x86_64-pc-windows-msvc')
  & (Join-Path $PSScriptRoot 'sign.ps1') -File 'target\x86_64-pc-windows-msvc\release\orbelo.exe' -CertThumbprint $CertThumbprint -PfxPath $PfxPath
}
Run cargo @('xtask', 'dist', '--target', 'x86_64-pc-windows-msvc')
if ($Sign) {
  Get-ChildItem dist\Orbelo-Setup-*.exe | ForEach-Object {
    & (Join-Path $PSScriptRoot 'sign.ps1') -File $_.FullName -CertThumbprint $CertThumbprint -PfxPath $PfxPath
  }
  # Les empreintes changent après la signature : on les recalcule.
  Get-ChildItem dist -File -Include *.exe, *.zip -Recurse | ForEach-Object {
    "{0}  {1}" -f (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower(), $_.Name
  } | Set-Content -Encoding ascii dist\SHA256SUMS.txt
}
Get-ChildItem dist | Format-Table Name, Length
