'use strict';

// Runs scripts/autostart.ps1 against fake ScheduledTasks/NetSecurity/process cmdlets, so the migration from the
// old task name "Code Autofill" to "Codehop" is tested without touching the real scheduled task or firewall.
// Module autoloading is switched off in the harness: a cmdlet the mocks forget fails instead of running for real.

const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { execFileSync } = require('node:child_process');

const SCRIPT = path.join(__dirname, '..', 'scripts', 'autostart.ps1');
const windows = process.platform === 'win32';

const HARNESS = String.raw`
param([string]$Script, [string]$Log)
$ErrorActionPreference = 'Stop'
Import-Module Microsoft.PowerShell.Utility, Microsoft.PowerShell.Management
$PSModuleAutoLoadingPreference = 'None'

function global:Reset-Mock([hashtable]$Tasks, [string[]]$Rules, [bool]$Admin) {
  $global:MockTasks = $Tasks; $global:MockRules = [System.Collections.ArrayList]@($Rules); $global:MockAdmin = $Admin
  $global:MockCalls = [System.Collections.ArrayList]@()
  $global:MockProcs = @(
    [pscustomobject]@{ Name = 'cmd.exe'; ProcessId = 101; ParentProcessId = 1; CommandLine = "cmd.exe /d /c ""node src\index.js >> ""$Log"" 2>&1""" },
    [pscustomobject]@{ Name = 'node.exe'; ProcessId = 102; ParentProcessId = 101; CommandLine = 'node src\index.js' },
    [pscustomobject]@{ Name = 'cmd.exe'; ProcessId = 201; ParentProcessId = 1; CommandLine = 'cmd.exe /c "node src\index.js"' },
    [pscustomobject]@{ Name = 'node.exe'; ProcessId = 202; ParentProcessId = 201; CommandLine = 'node src\index.js' }
  )
}
function global:Test-IsAdmin { $global:MockAdmin }
function global:Get-ScheduledTask { [CmdletBinding()] param([string]$TaskName)
  if ($global:MockTasks.ContainsKey($TaskName)) { [pscustomobject]@{ TaskName = $TaskName; State = $global:MockTasks[$TaskName] } } }
function global:Stop-ScheduledTask { [CmdletBinding()] param([string]$TaskName)
  [void]$global:MockCalls.Add("stop:$TaskName"); if ($global:MockTasks.ContainsKey($TaskName)) { $global:MockTasks[$TaskName] = 'Ready' } }
function global:Unregister-ScheduledTask { [CmdletBinding(SupportsShouldProcess = $true)] param([string]$TaskName)
  [void]$global:MockCalls.Add("unregister:$TaskName"); $global:MockTasks.Remove($TaskName) }
function global:Register-ScheduledTask { [CmdletBinding()] param([string]$TaskName, $Action, $Trigger, $Settings, $Principal, [switch]$Force)
  [void]$global:MockCalls.Add("register:$TaskName"); if (-not $global:MockTasks.ContainsKey($TaskName)) { $global:MockTasks[$TaskName] = 'Ready' }
  [pscustomobject]@{ TaskName = $TaskName } }
function global:Start-ScheduledTask { [CmdletBinding()] param([string]$TaskName)
  [void]$global:MockCalls.Add("start:$TaskName"); $global:MockTasks[$TaskName] = 'Running' }
function global:New-ScheduledTaskAction { [CmdletBinding()] param($Execute, $Argument, $WorkingDirectory) [pscustomobject]@{ Argument = $Argument } }
function global:New-ScheduledTaskTrigger { [CmdletBinding()] param([switch]$AtLogOn, $User) [pscustomobject]@{} }
function global:New-ScheduledTaskSettingsSet { [CmdletBinding()] param([switch]$AllowStartIfOnBatteries, [switch]$DontStopIfGoingOnBatteries, $RestartCount, $RestartInterval, $ExecutionTimeLimit, $MultipleInstances) [pscustomobject]@{} }
function global:New-ScheduledTaskPrincipal { [CmdletBinding()] param($UserId, $LogonType, $RunLevel) [pscustomobject]@{} }
function global:Get-NetFirewallRule { [CmdletBinding()] param([string]$DisplayName)
  foreach ($r in $global:MockRules) { if ($r -eq $DisplayName) { [pscustomobject]@{ DisplayName = $r } } } }
function global:Set-NetFirewallRule { [CmdletBinding()] param([string]$DisplayName, [string]$NewDisplayName)
  [void]$global:MockCalls.Add("fw-rename:$DisplayName"); for ($i = 0; $i -lt $global:MockRules.Count; $i++) { if ($global:MockRules[$i] -eq $DisplayName) { $global:MockRules[$i] = $NewDisplayName } } }
function global:Remove-NetFirewallRule { [CmdletBinding()] param([string]$DisplayName)
  [void]$global:MockCalls.Add("fw-remove:$DisplayName"); while ($global:MockRules.Contains($DisplayName)) { $global:MockRules.Remove($DisplayName) } }
function global:New-NetFirewallRule { throw 'not expected' }
function global:Get-CimInstance { [CmdletBinding()] param($ClassName, $Filter) $global:MockProcs }
function global:Stop-Process { [CmdletBinding()] param([int]$Id, [switch]$Force) [void]$global:MockCalls.Add("kill:$Id") }

function Invoke-Scenario([string]$Name, [scriptblock]$Body) {
  $out = & $Body 6>&1 | Out-String
  [pscustomobject]@{ name = $Name; tasks = $global:MockTasks; rules = @($global:MockRules); calls = @($global:MockCalls); output = $out }
}

$results = @()
Reset-Mock @{ 'Code Autofill' = 'Running'; 'Other' = 'Ready' } @('Code Autofill') $true
$results += Invoke-Scenario 'migrate' { & $Script }
$global:MockCalls.Clear()
$results += Invoke-Scenario 'second-run' { & $Script }

Reset-Mock @{ 'Code Autofill' = 'Running' } @('Code Autofill', 'Codehop companion') $true
$results += Invoke-Scenario 'both-rules' { & $Script }

Reset-Mock @{ 'Code Autofill' = 'Running' } @('Code Autofill') $false
$results += Invoke-Scenario 'not-admin' { & $Script }

Reset-Mock @{ 'Code Autofill' = 'Running' } @('Code Autofill') $true
$results += Invoke-Scenario 'whatif' { & $Script -WhatIf }

Reset-Mock @{ 'Code Autofill' = 'Running'; 'Codehop' = 'Running' } @() $true
$results += Invoke-Scenario 'remove' { & $Script -Remove }

Reset-Mock @{} @() $true
$results += Invoke-Scenario 'fresh' { & $Script }

$results | ConvertTo-Json -Depth 5 -Compress
`;

function runHarness() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'codehop-autostart-'));
  const harness = path.join(dir, 'harness.ps1');
  fs.writeFileSync(harness, '﻿' + HARNESS);
  const log = path.join(os.homedir(), '.code-autofill', 'companion.log');
  try {
    const out = execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-File', harness, '-Script', SCRIPT, '-Log', log], {
      encoding: 'utf8',
      timeout: 60_000,
    });
    const json = JSON.parse(out.trim().split(/\r?\n/).pop());
    return Object.fromEntries(json.map((r) => [r.name, r]));
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
}

test('autostart.ps1 parses without errors', { skip: !windows && 'Windows only' }, () => {
  const cmd = `$e=$null;[void][System.Management.Automation.Language.Parser]::ParseFile('${SCRIPT.replace(/'/g, "''")}',[ref]$null,[ref]$e);if($e){$e|Out-String;exit 1}`;
  execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', cmd], { encoding: 'utf8' });
});

test('autostart.ps1 migrates "Code Autofill" to "Codehop" and is safe to run twice', { skip: !windows && 'Windows only' }, () => {
  const r = runHarness();
  const names = (s) => Object.keys(s.tasks).sort();

  // first run: old task stopped and removed, its companion processes ended, new task registered and started
  assert.deepEqual(names(r.migrate), ['Codehop', 'Other']);
  assert.equal(r.migrate.tasks.Codehop, 'Running');
  assert.equal(r.migrate.tasks.Other, 'Ready');
  assert.deepEqual(r.migrate.rules, ['Codehop companion']);
  assert.ok(r.migrate.calls.includes('stop:Code Autofill'));
  assert.ok(r.migrate.calls.includes('unregister:Code Autofill'));
  assert.ok(r.migrate.calls.includes('kill:101') && r.migrate.calls.includes('kill:102'));
  assert.ok(!r.migrate.calls.includes('kill:201') && !r.migrate.calls.includes('kill:202'), 'unrelated node process was killed');
  assert.ok(r.migrate.calls.indexOf('unregister:Code Autofill') < r.migrate.calls.indexOf('register:Codehop'));

  // second run: nothing to migrate, nothing stopped, still exactly one task
  assert.deepEqual(names(r['second-run']), ['Codehop', 'Other']);
  assert.deepEqual(r['second-run'].rules, ['Codehop companion']);
  assert.ok(!r['second-run'].calls.some((c) => /^(stop|unregister|kill|fw-)/.test(c)), r['second-run'].calls.join(', '));

  // both firewall rules present: the old one is removed
  assert.deepEqual(r['both-rules'].rules, ['Codehop companion']);
  assert.ok(r['both-rules'].calls.includes('fw-remove:Code Autofill'));

  // without admin rights the rule is left alone and the command to run is printed
  assert.deepEqual(r['not-admin'].rules, ['Code Autofill']);
  assert.match(r['not-admin'].output, /Set-NetFirewallRule -DisplayName 'Code Autofill' -NewDisplayName 'Codehop companion'/);
  assert.deepEqual(names(r['not-admin']), ['Codehop']);

  // -WhatIf changes nothing
  assert.deepEqual(r.whatif.calls, []);
  assert.deepEqual(names(r.whatif), ['Code Autofill']);
  assert.deepEqual(r.whatif.rules, ['Code Autofill']);

  // -Remove removes the new and the old task
  assert.deepEqual(names(r.remove), []);

  // fresh install: one task, no firewall rule created
  assert.deepEqual(names(r.fresh), ['Codehop']);
  assert.deepEqual(r.fresh.rules, []);
  assert.ok(!r.fresh.calls.some((c) => /^(stop|unregister|kill)/.test(c)));
});
