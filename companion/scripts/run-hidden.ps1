# Startet den Code-Dienst und schreibt die Ausgabe ins Protokoll. Wird vom Autostart (Aufgabenplanung)
# in einem versteckten Fenster aufgerufen. Endet Node mit Fehler, startet die Aufgabenplanung neu.
$ErrorActionPreference = 'Continue'
$dir = Split-Path -Parent $PSScriptRoot
$logDir = Join-Path $env:USERPROFILE '.code-autofill'
New-Item -ItemType Directory -Force $logDir | Out-Null
$log = Join-Path $logDir 'companion.log'

# Protokoll klein halten
if ((Test-Path $log) -and (Get-Item $log).Length -gt 5MB) { Move-Item $log "$log.1" -Force }

Set-Location $dir
# Über cmd umleiten: schreibt die UTF-8-Ausgabe von Node unverändert (PowerShell würde sie umkodieren)
& cmd.exe /d /c "node src\index.js >> `"$log`" 2>&1"
exit $LASTEXITCODE
