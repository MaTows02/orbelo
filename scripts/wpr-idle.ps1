<#
.SYNOPSIS
  Capture ETW (Windows Performance Recorder) d'Orbelo au repos, à ouvrir dans WPA.

.DESCRIPTION
  Nécessite une console administrateur (WPR l'exige) ; Orbelo lui-même reste
  lancé en utilisateur standard. Capture les profils CPU (échantillonnage +
  changements de contexte) pendant -Seconds secondes.

  Dans WPA : CPU Usage (Precise) > filtrer orbelo.exe. Le nombre de
  « context switches » d'orbelo au repos strict doit être proche de zéro
  (aucun timer, aucun polling) ; chaque frappe clavier en produit un (WM_INPUT).

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\wpr-idle.ps1 -Seconds 120
#>
param([int]$Seconds = 120)

$ErrorActionPreference = 'Stop'
if (-not (Get-Process orbelo -ErrorAction SilentlyContinue)) { throw "Lancez d'abord orbelo.exe" }
$out = Join-Path (Get-Location) ("mesures\orbelo-repos-{0}.etl" -f (Get-Date -Format 'yyyyMMdd-HHmmss'))
New-Item -ItemType Directory -Force -Path (Split-Path $out) | Out-Null
wpr -cancel 2>$null | Out-Null
wpr -start CPU -filemode
Write-Host "Capture en cours pendant $Seconds s : ne touchez à rien..."
Start-Sleep -Seconds $Seconds
wpr -stop $out "Orbelo idle"
Write-Host "Trace : $out  (ouvrir avec wpa.exe)"
