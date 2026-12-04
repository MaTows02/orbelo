<#
.SYNOPSIS
  Mesure la consommation d'Orbelo au repos (CPU, mémoire, handles, threads, réseau).

.DESCRIPTION
  Échantillonne le processus orbelo.exe (et ses éventuels processus enfants)
  une fois par seconde pendant -Minutes minutes, sans le toucher.
  Ne touchez ni la souris ni Maj pendant la mesure si vous voulez une mesure
  « au repos strict » ; tapez normalement au clavier pour une mesure « repos
  avec saisie » (Orbelo reçoit alors un WM_INPUT par frappe).

  Produit un CSV et un résumé dans .\mesures\.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\measure-idle.ps1 -Minutes 10
#>
param(
  [int]$Minutes = 10,
  [string]$Exe = "",
  [switch]$NoLaunch
)

$ErrorActionPreference = 'Stop'
$outDir = Join-Path (Get-Location) 'mesures'
New-Item -ItemType Directory -Force -Path $outDir | Out-Null
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$csv = Join-Path $outDir "repos-$stamp.csv"

if (-not $Exe) {
  $Exe = @("$PSScriptRoot\..\orbelo.exe", "$PSScriptRoot\..\target\release\orbelo.exe") |
    Where-Object { Test-Path $_ } | Select-Object -First 1
}
if (-not $NoLaunch) {
  if (-not $Exe) { throw "orbelo.exe introuvable : passez -Exe <chemin>" }
  if (-not (Test-Path $Exe)) { throw "Exécutable introuvable : $Exe (compilez avec scripts\build.ps1)" }
  Get-Process orbelo -ErrorAction SilentlyContinue | Stop-Process -Force
  Start-Process -FilePath $Exe | Out-Null
  Write-Host "Orbelo lancé. Attente de 15 s de stabilisation avant la mesure..."
  Start-Sleep -Seconds 15
}

$p = Get-Process orbelo -ErrorAction Stop | Select-Object -First 1
$procId = $p.Id
$cores = [Environment]::ProcessorCount

function Get-Tree([int]$root) {
  $all = Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId
  $ids = @($root); $queue = @($root)
  while ($queue.Count) {
    $cur = $queue[0]; $queue = $queue[1..($queue.Count)]
    $kids = $all | Where-Object ParentProcessId -eq $cur | ForEach-Object ProcessId
    $ids += $kids; $queue += $kids
  }
  $ids | Where-Object { $_ } | Select-Object -Unique
}

function Snapshot {
  $ids = Get-Tree $procId
  $ps = Get-Process -Id $ids -ErrorAction SilentlyContinue
  [pscustomobject]@{
    CpuTotal  = [TimeSpan]::FromTicks((($ps | ForEach-Object { $_.TotalProcessorTime.Ticks }) | Measure-Object -Sum).Sum)
    Private   = ($ps | Measure-Object -Property PrivateMemorySize64 -Sum).Sum
    WorkingSet= ($ps | Measure-Object -Property WorkingSet64 -Sum).Sum
    Handles   = ($ps | Measure-Object -Property HandleCount -Sum).Sum
    Threads   = ($ps | ForEach-Object { $_.Threads.Count } | Measure-Object -Sum).Sum
    Count     = @($ps).Count
    Ids       = $ids
  }
}

Write-Host "Mesure de $Minutes min sur PID $procId ($cores processeurs logiques)..."
$rows = New-Object System.Collections.Generic.List[object]
$prev = Snapshot
$sw = [Diagnostics.Stopwatch]::StartNew()
$prevT = $sw.Elapsed
$net = 0
for ($i = 0; $i -lt $Minutes * 60; $i++) {
  Start-Sleep -Seconds 1
  $cur = Snapshot
  $t = $sw.Elapsed
  $cpuPct = 100.0 * ($cur.CpuTotal - $prev.CpuTotal).TotalMilliseconds / (($t - $prevT).TotalMilliseconds * $cores)
  $tcp = @(Get-NetTCPConnection -ErrorAction SilentlyContinue | Where-Object { $cur.Ids -contains $_.OwningProcess }).Count
  $udp = @(Get-NetUDPEndpoint -ErrorAction SilentlyContinue | Where-Object { $cur.Ids -contains $_.OwningProcess }).Count
  $net = [Math]::Max($net, $tcp + $udp)
  $rows.Add([pscustomobject]@{
    t_s = [Math]::Round($t.TotalSeconds, 1)
    cpu_pct_total = [Math]::Round($cpuPct, 4)
    private_mb = [Math]::Round($cur.Private / 1MB, 2)
    working_set_mb = [Math]::Round($cur.WorkingSet / 1MB, 2)
    handles = $cur.Handles
    threads = $cur.Threads
    processes = $cur.Count
    sockets = $tcp + $udp
  })
  $prev = $cur; $prevT = $t
}
$rows | Export-Csv -NoTypeInformation -Path $csv -Encoding UTF8

$cpu = $rows | Measure-Object cpu_pct_total -Average -Maximum
$zero = @($rows | Where-Object { $_.cpu_pct_total -eq 0 }).Count
$priv = $rows | Measure-Object private_mb -Average -Minimum -Maximum
$ws = $rows | Measure-Object working_set_mb -Average -Maximum
$os = Get-CimInstance Win32_OperatingSystem
$cpuName = (Get-CimInstance Win32_Processor | Select-Object -First 1).Name

$summary = @"
Orbelo — mesure au repos ($stamp)
Machine : $cpuName, $cores processeurs logiques, $($os.Caption) $($os.Version)
Durée : $Minutes min, 1 échantillon/s ($($rows.Count) échantillons)
CPU (% du total machine) : moyenne $([Math]::Round($cpu.Average,4)) %, max $([Math]::Round($cpu.Maximum,4)) %, échantillons à 0 : $zero / $($rows.Count)
  Objectif : moyenne < 0,1 %  => $(if ($cpu.Average -lt 0.1) {'ATTEINT'} else {'NON ATTEINT'})
Mémoire privée : min $($priv.Minimum) Mo, moy $([Math]::Round($priv.Average,2)) Mo, max $($priv.Maximum) Mo
  Objectif : 5 à 20 Mo  => $(if ($priv.Maximum -le 20) {'ATTEINT'} else {'NON ATTEINT'})
Jeu de travail : moy $([Math]::Round($ws.Average,2)) Mo, max $($ws.Maximum) Mo
Handles (dernier) : $($rows[-1].handles) ; threads : $($rows[-1].threads) ; processus : $($rows[-1].processes)
Sockets réseau ouverts (max) : $net  => objectif 0 : $(if ($net -eq 0) {'ATTEINT'} else {'NON ATTEINT'})
Note : la précision de TotalProcessorTime est d'environ 15,6 ms ; pour une mesure fine, utilisez scripts\wpr-idle.ps1.
CSV : $csv
"@
$summary | Tee-Object -FilePath (Join-Path $outDir "repos-$stamp.txt")
