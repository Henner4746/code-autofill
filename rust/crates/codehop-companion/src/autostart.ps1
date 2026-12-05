# Sets up the companion to start hidden at every Windows sign-in and to restart after a crash.
# Run by "codehop-companion autostart install" (remove: "codehop-companion autostart remove", dry run: --what-if)
# with the path of the executable. Port of companion/scripts/autostart.ps1.
#
# The scheduled task is called "Codehop" and the firewall rule "Codehop companion". A task or firewall rule left over
# under the old name "Code Autofill" is migrated, and a "Codehop" task that still starts the Node.js companion (or
# another copy of this program) is replaced, so there is never a second autostart. Running this again changes nothing.
# The data dir (%USERPROFILE%\.code-autofill) stays the same.
[CmdletBinding(SupportsShouldProcess = $true)]
param([Parameter(Mandatory = $true)][string]$Exe, [switch]$Remove)

$ErrorActionPreference = 'Stop'
$taskName = 'Codehop'
$legacyTaskName = 'Code Autofill'
$ruleName = 'Codehop companion'
$legacyRuleName = 'Code Autofill'

$dir = Split-Path -Parent $Exe
$exeName = Split-Path -Leaf $Exe
$log = Join-Path (Join-Path $env:USERPROFILE '.code-autofill') 'companion.log'

# The companion runs in a hidden PowerShell window and writes its own log (run --log). If it exits with an error,
# Task Scheduler starts it again.
$quotedExe = $Exe.Replace("'", "''")
$argument = "-NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -Command `"& '$quotedExe' run --log; exit `$LASTEXITCODE`""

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

# Stopping a task ends the program it started, but not always the companion below it. Only companions started by an
# autostart are ended: the Node.js runner (recognised by the log file and src\index.js on its command line) with its
# node.exe, and this program started with "run --log".
function Stop-CompanionProcess {
    $procs = @(Get-CimInstance -ClassName Win32_Process -Filter "Name = 'cmd.exe' OR Name = 'node.exe' OR Name = '$exeName'" -ErrorAction SilentlyContinue)
    $targets = @()
    $runners = @($procs | Where-Object { $_.Name -eq 'cmd.exe' -and $_.CommandLine -and $_.CommandLine.Contains($log) -and $_.CommandLine.Contains('src\index.js') })
    foreach ($r in $runners) {
        $targets += @($procs | Where-Object { $_.Name -eq 'node.exe' -and $_.ParentProcessId -eq $r.ProcessId })
        $targets += @($r)
    }
    $targets += @($procs | Where-Object { $_.Name -eq $exeName -and $_.CommandLine -and $_.CommandLine.Contains('run --log') -and $_.ProcessId -ne $PID })
    foreach ($p in $targets) {
        if ($PSCmdlet.ShouldProcess("$($p.Name) (PID $($p.ProcessId))", 'Stop process')) {
            Stop-Process -Id $p.ProcessId -Force -ErrorAction SilentlyContinue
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
# A "Codehop" task that starts something else (the Node.js companion, another copy of this program): replace it
$existing = Get-TaskByName $taskName
if ($existing -and -not (@($existing.Actions | ForEach-Object { $_.Arguments }) -contains $argument)) {
    if (Remove-TaskByName $taskName) { Write-Host "Bisheriger Autostart '$taskName' wird ersetzt." }
}
Update-FirewallRule

$action = New-ScheduledTaskAction -Execute 'powershell.exe' -Argument $argument -WorkingDirectory $dir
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
