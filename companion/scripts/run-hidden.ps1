# Starts the companion and appends its output to the log. Called by the autostart (Task Scheduler)
# in a hidden window. If Node exits with an error, Task Scheduler restarts it.
$ErrorActionPreference = 'Continue'
$dir = Split-Path -Parent $PSScriptRoot
$logDir = Join-Path $env:USERPROFILE '.code-autofill'
New-Item -ItemType Directory -Force $logDir | Out-Null
$log = Join-Path $logDir 'companion.log'

# Keep the log small
if ((Test-Path $log) -and (Get-Item $log).Length -gt 5MB) { Move-Item $log "$log.1" -Force }

Set-Location $dir
# Redirect through cmd: it writes Node's UTF-8 output unchanged (PowerShell would re-encode it)
& cmd.exe /d /c "node src\index.js >> `"$log`" 2>&1"
exit $LASTEXITCODE
