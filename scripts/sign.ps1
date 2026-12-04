<#
.SYNOPSIS
  Signe un exécutable d'Orbelo avec signtool (Windows SDK), si vous disposez
  d'un certificat de signature de code. Facultatif : Orbelo fonctionne sans.

.DESCRIPTION
  La signature et l'horodatage se font sur la machine de compilation. Orbelo
  ne vérifie rien en ligne à l'exécution : la vérification de la signature est
  faite par Windows (SmartScreen, Propriétés > Signatures numériques).

  Certificat : soit dans le magasin de l'utilisateur (-CertThumbprint), soit
  dans un fichier PFX (-PfxPath, le mot de passe est demandé).
  Horodatage : -TimestampUrl (serveur RFC 3161 de votre autorité) ; sans lui,
  la signature devient invalide à l'expiration du certificat.

.EXAMPLE
  scripts\sign.ps1 -File dist\Orbelo-Setup-0.1.0.exe -CertThumbprint 0123ABCD... -TimestampUrl http://timestamp.example.com
#>
param(
  [Parameter(Mandatory)][string]$File,
  [string]$CertThumbprint,
  [string]$PfxPath,
  [string]$TimestampUrl
)
$ErrorActionPreference = 'Stop'
$signtool = Get-Command signtool.exe -ErrorAction SilentlyContinue
if (-not $signtool) {
  $sdk = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" -ErrorAction SilentlyContinue |
    Sort-Object FullName -Descending | Select-Object -First 1
  if (-not $sdk) { throw 'signtool.exe introuvable : installez le Windows SDK (composant « Signing Tools »).' }
  $signtool = $sdk.FullName
} else { $signtool = $signtool.Source }

$argv = @('sign', '/fd', 'SHA256', '/d', 'Orbelo')
if ($CertThumbprint) { $argv += @('/sha1', $CertThumbprint) }
elseif ($PfxPath) {
  $pw = Read-Host -AsSecureString 'Mot de passe du fichier PFX'
  $plain = [Runtime.InteropServices.Marshal]::PtrToStringAuto([Runtime.InteropServices.Marshal]::SecureStringToBSTR($pw))
  $argv += @('/f', $PfxPath, '/p', $plain)
}
else { throw 'Indiquez -CertThumbprint ou -PfxPath.' }
if ($TimestampUrl) { $argv += @('/tr', $TimestampUrl, '/td', 'SHA256') }
$argv += $File
& $signtool @argv
if ($LASTEXITCODE -ne 0) { throw "signature échouée : $File" }
& $signtool verify /pa $File
