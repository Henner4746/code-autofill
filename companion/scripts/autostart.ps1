# Richtet den Code-Dienst so ein, dass er bei jeder Windows-Anmeldung unsichtbar startet
# und nach einem Absturz neu startet.  Aufruf:  npm run autostart   (Entfernen: npm run autostart -- -Remove)
# Probelauf ohne Aenderung:  npm run autostart -- -WhatIf
#
# Rename to Codehop: the scheduled task is now called "Codehop" and the firewall rule "Codehop companion".
# A task or firewall rule left over under the old name "Code Autofill" is migrated, so there is never a second
# autostart. Running the script again changes nothing. Data dir (%USERPROFILE%\.code-autofill) stays the same.
[CmdletBinding(SupportsShouldProcess = $true)]
param([switch]$Remove)

$ErrorActionPreference = 'Stop'
$taskName = 'Codehop'
$legacyTaskName = 'Code Autofill'
$ruleName = 'Codehop companion'
$legacyRuleName = 'Code Autofill'

$dir = Split-Path -Parent $PSScriptRoot
$log = Join-Path (Join-Path $env:USERPROFILE '.code-autofill') 'companion.log'

# The tests replace this check with their own function of the same name.
if (-not (Get-Command Test-IsAdmin -CommandType Function -ErrorAction SilentlyContinue)) {
    function Test-IsAdmin {
        $id = [Security.Principal.WindowsIdentity]::GetCurrent()
        return ([Security.Principal.WindowsPrincipal]$id).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
    }
}

function Get-TaskByName([string]$name) {
    Get-ScheduledTask -TaskName $name -ErrorAction SilentlyContinue
}

# Stopping a task ends run-hidden.ps1, but not always the node process it started. Only processes started by
# run-hidden.ps1 for this companion are ended: they are recognised by the log file on their command line.
function Stop-CompanionProcess {
    $procs = @(Get-CimInstance -ClassName Win32_Process -Filter "Name = 'cmd.exe' OR Name = 'node.exe'" -ErrorAction SilentlyContinue)
    $runners = @($procs | Where-Object { $_.Name -eq 'cmd.exe' -and $_.CommandLine -and $_.CommandLine.Contains($log) -and $_.CommandLine.Contains('src\index.js') })
    foreach ($r in $runners) {
        $children = @($procs | Where-Object { $_.Name -eq 'node.exe' -and $_.ParentProcessId -eq $r.ProcessId })
        foreach ($p in @($children) + @($r)) {
            if ($PSCmdlet.ShouldProcess("$($p.Name) (PID $($p.ProcessId))", 'Stop process')) {
                Stop-Process -Id $p.ProcessId -Force -ErrorAction SilentlyContinue
            }
        }
    }
}

function Remove-TaskByName([string]$name) {
    $task = Get-TaskByName $name
    if (-not $task) { return $false }
    if ($PSCmdlet.ShouldProcess("scheduled task '$name'", 'Stop and unregister')) {
        Stop-ScheduledTask -TaskName $name -ErrorAction SilentlyContinue | Out-Null
        Stop-CompanionProcess | Out-Null
        Unregister-ScheduledTask -TaskName $name -Confirm:$false | Out-Null
        return $true
    }
    return $false
}

function Update-FirewallRule {
    $legacy = @(Get-NetFirewallRule -DisplayName $legacyRuleName -ErrorAction SilentlyContinue)
    if (-not $legacy.Count) { return }
    $current = @(Get-NetFirewallRule -DisplayName $ruleName -ErrorAction SilentlyContinue)
    if (-not (Test-IsAdmin)) {
        Write-Host "Firewall-Regel '$legacyRuleName' heisst jetzt '$ruleName'. Zum Umbenennen PowerShell als Administrator:"
        if ($current.Count) { Write-Host "  Remove-NetFirewallRule -DisplayName '$legacyRuleName'" }
        else { Write-Host "  Set-NetFirewallRule -DisplayName '$legacyRuleName' -NewDisplayName '$ruleName'" }
        return
    }
    if ($current.Count) {
        if ($PSCmdlet.ShouldProcess("firewall rule '$legacyRuleName'", 'Remove (replaced by an existing rule)')) {
            Remove-NetFirewallRule -DisplayName $legacyRuleName
        }
    } elseif ($PSCmdlet.ShouldProcess("firewall rule '$legacyRuleName'", "Rename to '$ruleName'")) {
        Set-NetFirewallRule -DisplayName $legacyRuleName -NewDisplayName $ruleName
    }
    Write-Host "Firewall-Regel heisst jetzt '$ruleName'."
}

if ($Remove) {
    $removed = @($taskName, $legacyTaskName | Where-Object { Remove-TaskByName $_ })
    if ($removed.Count) { Write-Host "Autostart entfernt." } else { Write-Host "Kein Autostart eingerichtet." }
    return
}

# Old autostart under the previous name: stop and remove it first, so only one companion runs
if (Remove-TaskByName $legacyTaskName) { Write-Host "Alter Autostart '$legacyTaskName' entfernt." }
Update-FirewallRule

# Verstecktes PowerShell-Fenster, das Node startet und die Ausgabe protokolliert
$runner = Join-Path $PSScriptRoot 'run-hidden.ps1'
$action = New-ScheduledTaskAction -Execute 'powershell.exe' `
    -Argument "-NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -File `"$runner`"" -WorkingDirectory $dir
$trigger = New-ScheduledTaskTrigger -AtLogOn -User "$env:USERDOMAIN\$env:USERNAME"
$settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
    -RestartCount 999 -RestartInterval (New-TimeSpan -Minutes 1) -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew
$principal = New-ScheduledTaskPrincipal -UserId "$env:USERDOMAIN\$env:USERNAME" -LogonType Interactive -RunLevel Limited

if ($PSCmdlet.ShouldProcess("scheduled task '$taskName'", 'Register and start')) {
    Register-ScheduledTask -TaskName $taskName -Action $action -Trigger $trigger -Settings $settings -Principal $principal -Force | Out-Null
    # MultipleInstances IgnoreNew: if the companion is already running, this does not start a second one
    Start-ScheduledTask -TaskName $taskName
    Write-Host "Autostart '$taskName' eingerichtet und gestartet. Protokoll: $log"
}
