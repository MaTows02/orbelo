<#
.SYNOPSIS
  Résume les latences d'apparition du menu journalisées par Orbelo.

.DESCRIPTION
  Orbelo écrit une ligne « LAT ... » à chaque ouverture du menu dans
  %LOCALAPPDATA%\Orbelo\orbelo.log. Ce script en extrait :
    - maj→dragenter : de la réception de Maj (WM_INPUT) à l'appel DragEnter
      envoyé par l'Explorateur (dépend de la boucle OLE de l'Explorateur) ;
    - dragenter→visible : lecture des fichiers + rendu + UpdateLayeredWindow ;
    - total : de Maj à la publication de l'image (hors composition DWM,
      qui ajoute au plus une trame d'écran : 16,7 ms à 60 Hz, 4,2 ms à 240 Hz).
  Il résume aussi les temps de re-rendu au survol (lignes « survol », option --verbose).

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\latency-report.ps1
#>
param([string]$Log = "$env:LOCALAPPDATA\Orbelo\orbelo.log")

if (-not (Test-Path $Log)) { throw "Journal introuvable : $Log" }
$lines = Get-Content $Log -Encoding UTF8

function Stats($name, [double[]]$v) {
  if (-not $v -or $v.Count -eq 0) { "{0,-22} aucune donnée" -f $name; return }
  $s = $v | Sort-Object
  $p = { param($q) $s[[Math]::Min($s.Count - 1, [Math]::Floor($q * ($s.Count - 1) + 0.5))] }
  "{0,-22} n={1,-4} min={2,7:N2}  médiane={3,7:N2}  p95={4,7:N2}  max={5,7:N2} ms" -f $name, $s.Count, $s[0], (& $p 0.5), (& $p 0.95), $s[-1]
}

$enter = @(); $vis = @(); $total = @(); $render = @(); $hover = @()
foreach ($l in $lines) {
  if ($l -match 'LAT maj→dragenter=([\d.]+) ms dragenter→visible=([\d.]+) ms total=([\d.]+) ms rendu=([\d.]+)') {
    $enter += [double]$Matches[1]; $vis += [double]$Matches[2]; $total += [double]$Matches[3]; $render += [double]$Matches[4]
  } elseif ($l -match 'survol .* rendu=([\d.]+) ms') {
    $hover += [double]$Matches[1]
  }
}
"Orbelo — latences d'après $Log"
Stats 'Maj → DragEnter' $enter
Stats 'DragEnter → visible' $vis
Stats 'Total (hors DWM)' $total
Stats 'Rendu à l''ouverture' $render
Stats 'Re-rendu au survol' $hover
if ($total.Count) {
  $ok = @($total | Where-Object { $_ -lt 50 }).Count
  "Objectif < 50 ms : $ok / $($total.Count) ouvertures"
}
$lines | Where-Object { $_ -match 'DÉMARRAGE|MÉMOIRE' } | Select-Object -First 6
