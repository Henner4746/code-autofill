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
$log = Join-Path (Join-Path $env:USERPROFILE '.code-autofill') 'companion.log'

# Verstecktes PowerShell-Fenster, das Node startet und die Ausgabe protokolliert
$runner = Join-Path $PSScriptRoot 'run-hidden.ps1'
$action = New-ScheduledTaskAction -Execute 'powershell.exe' `
    -Argument "-NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -File `"$runner`"" -WorkingDirectory $dir
$trigger = New-ScheduledTaskTrigger -AtLogOn -User "$env:USERDOMAIN\$env:USERNAME"
$settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
    -RestartCount 999 -RestartInterval (New-TimeSpan -Minutes 1) -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew
$principal = New-ScheduledTaskPrincipal -UserId "$env:USERDOMAIN\$env:USERNAME" -LogonType Interactive -RunLevel Limited

Register-ScheduledTask -TaskName $taskName -Action $action -Trigger $trigger -Settings $settings -Principal $principal -Force | Out-Null
Start-ScheduledTask -TaskName $taskName
Write-Host "Autostart eingerichtet und gestartet. Protokoll: $log"
