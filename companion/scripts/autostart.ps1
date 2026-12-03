# Richtet den Code-Dienst so ein, dass er bei jeder Windows-Anmeldung unsichtbar startet
# und nach einem Absturz neu startet.  Aufruf:  npm run autostart   (Entfernen: npm run autostart -- -Remove)
param([switch]$Remove)

$ErrorActionPreference = 'Stop'
$taskName = 'Code Autofill'

if ($Remove) {
    Unregister-ScheduledTask -TaskName $taskName -Confirm:$false -ErrorAction SilentlyContinue
    Write-Host "Autostart entfernt."
    return
}

$dir = Split-Path -Parent $PSScriptRoot
$node = (Get-Command node).Source
$logDir = Join-Path $env:USERPROFILE '.code-autofill'
New-Item -ItemType Directory -Force $logDir | Out-Null
$log = Join-Path $logDir 'companion.log'

# conhost --headless: ohne sichtbares Konsolenfenster
$cmd = "`"$node`" `"$dir\src\index.js`" >> `"$log`" 2>&1"
$action = New-ScheduledTaskAction -Execute 'conhost.exe' -Argument "--headless cmd.exe /d /c `"$cmd`"" -WorkingDirectory $dir
$trigger = New-ScheduledTaskTrigger -AtLogOn -User "$env:USERDOMAIN\$env:USERNAME"
$settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
    -RestartCount 999 -RestartInterval (New-TimeSpan -Minutes 1) -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew
$principal = New-ScheduledTaskPrincipal -UserId "$env:USERDOMAIN\$env:USERNAME" -LogonType Interactive -RunLevel Limited

Register-ScheduledTask -TaskName $taskName -Action $action -Trigger $trigger -Settings $settings -Principal $principal -Force | Out-Null
Start-ScheduledTask -TaskName $taskName
Write-Host "Autostart eingerichtet und gestartet. Protokoll: $log"
