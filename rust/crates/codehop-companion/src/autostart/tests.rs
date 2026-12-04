//! Port of companion/test/autostart.test.js: runs the embedded script against fake ScheduledTasks, NetSecurity and
//! process cmdlets, so the migration from "Code Autofill" (and from the Node.js "Codehop" task) is tested without
//! touching the real scheduled tasks or firewall. Module autoloading is switched off in the harness: a cmdlet the
//! mocks forget fails instead of running for real.

use serde_json::Value;

const HARNESS: &str = r#"
param([string]$Script, [string]$Log, [string]$Exe)
$ErrorActionPreference = 'Stop'
Import-Module Microsoft.PowerShell.Utility, Microsoft.PowerShell.Management
$PSModuleAutoLoadingPreference = 'None'

$global:NodeArgs = '-NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -File "C:\code-autofill\companion\scripts\run-hidden.ps1"'
function global:Reset-Mock([hashtable]$Tasks, [string[]]$Rules, [bool]$Admin) {
  $global:MockTasks = $Tasks; $global:MockRules = [System.Collections.ArrayList]@($Rules); $global:MockAdmin = $Admin
  $global:MockArgs = @{}
  foreach ($k in @($Tasks.Keys)) { $global:MockArgs[$k] = $global:NodeArgs }
  $global:MockCalls = [System.Collections.ArrayList]@()
  $global:MockProcs = @(
    [pscustomobject]@{ Name = 'cmd.exe'; ProcessId = 101; ParentProcessId = 1; CommandLine = "cmd.exe /d /c ""node src\index.js >> ""$Log"" 2>&1""" },
    [pscustomobject]@{ Name = 'node.exe'; ProcessId = 102; ParentProcessId = 101; CommandLine = 'node src\index.js' },
    [pscustomobject]@{ Name = 'cmd.exe'; ProcessId = 201; ParentProcessId = 1; CommandLine = 'cmd.exe /c "node src\index.js"' },
    [pscustomobject]@{ Name = 'node.exe'; ProcessId = 202; ParentProcessId = 201; CommandLine = 'node src\index.js' },
    [pscustomobject]@{ Name = 'codehop-companion.exe'; ProcessId = 301; ParentProcessId = 300; CommandLine = """$Exe"" run --log" },
    [pscustomobject]@{ Name = 'codehop-companion.exe'; ProcessId = 401; ParentProcessId = 1; CommandLine = """$Exe"" doctor" }
  )
}
function global:Test-IsAdmin { $global:MockAdmin }
function global:Get-ScheduledTask { [CmdletBinding()] param([string]$TaskName)
  if ($global:MockTasks.ContainsKey($TaskName)) {
    [pscustomobject]@{ TaskName = $TaskName; State = $global:MockTasks[$TaskName]; Actions = @([pscustomobject]@{ Arguments = $global:MockArgs[$TaskName] }) } } }
function global:Stop-ScheduledTask { [CmdletBinding()] param([string]$TaskName)
  [void]$global:MockCalls.Add("stop:$TaskName"); if ($global:MockTasks.ContainsKey($TaskName)) { $global:MockTasks[$TaskName] = 'Ready' } }
function global:Unregister-ScheduledTask { [CmdletBinding(SupportsShouldProcess = $true)] param([string]$TaskName)
  [void]$global:MockCalls.Add("unregister:$TaskName"); $global:MockTasks.Remove($TaskName); $global:MockArgs.Remove($TaskName) }
function global:Register-ScheduledTask { [CmdletBinding()] param([string]$TaskName, $Action, $Trigger, $Settings, $Principal, [switch]$Force)
  [void]$global:MockCalls.Add("register:$TaskName"); if (-not $global:MockTasks.ContainsKey($TaskName)) { $global:MockTasks[$TaskName] = 'Ready' }
  $global:MockArgs[$TaskName] = $Action.Argument; $global:LastAction = $Action
  [pscustomobject]@{ TaskName = $TaskName } }
function global:Start-ScheduledTask { [CmdletBinding()] param([string]$TaskName)
  [void]$global:MockCalls.Add("start:$TaskName"); $global:MockTasks[$TaskName] = 'Running' }
function global:New-ScheduledTaskAction { [CmdletBinding()] param($Execute, $Argument, $WorkingDirectory) [pscustomobject]@{ Execute = $Execute; Argument = $Argument; WorkingDirectory = $WorkingDirectory } }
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
  [pscustomobject]@{ name = $Name; tasks = $global:MockTasks; args = $global:MockArgs; rules = @($global:MockRules); calls = @($global:MockCalls); output = $out; action = $global:LastAction }
}

$results = @()
Reset-Mock @{ 'Code Autofill' = 'Running'; 'Other' = 'Ready' } @('Code Autofill') $true
$global:MockArgs['Other'] = 'other'
$results += Invoke-Scenario 'migrate' { & $Script -Exe $Exe }
$global:MockCalls.Clear()
$results += Invoke-Scenario 'second-run' { & $Script -Exe $Exe }

Reset-Mock @{ 'Codehop' = 'Running' } @('Codehop companion') $true
$results += Invoke-Scenario 'node-task' { & $Script -Exe $Exe }

Reset-Mock @{ 'Code Autofill' = 'Running' } @('Code Autofill', 'Codehop companion') $true
$results += Invoke-Scenario 'both-rules' { & $Script -Exe $Exe }

Reset-Mock @{ 'Code Autofill' = 'Running' } @('Code Autofill') $false
$results += Invoke-Scenario 'not-admin' { & $Script -Exe $Exe }

Reset-Mock @{ 'Code Autofill' = 'Running' } @('Code Autofill') $true
$results += Invoke-Scenario 'whatif' { & $Script -Exe $Exe -WhatIf }

Reset-Mock @{ 'Code Autofill' = 'Running'; 'Codehop' = 'Running' } @() $true
$results += Invoke-Scenario 'remove' { & $Script -Exe $Exe -Remove }

Reset-Mock @{} @() $true
$results += Invoke-Scenario 'fresh' { & $Script -Exe $Exe }

$results | ConvertTo-Json -Depth 5 -Compress
"#;

fn run_harness() -> Value {
    let dir = std::env::temp_dir().join(format!(
        "codehop-autostart-{}",
        crate::util::random_token(6)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let script = super::write_script(&dir).unwrap();
    let harness = dir.join("harness.ps1");
    let mut data = vec![0xEF, 0xBB, 0xBF];
    data.extend_from_slice(HARNESS.as_bytes());
    std::fs::write(&harness, data).unwrap();
    let log = crate::config::home_dir()
        .join(".code-autofill")
        .join("companion.log");
    let exe = r"C:\Program Files\Henrik's Codehop\codehop-companion.exe";
    let out = std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(&harness)
        .arg("-Script")
        .arg(&script)
        .arg("-Log")
        .arg(&log)
        .arg("-Exe")
        .arg(exe)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let last = stdout
        .lines()
        .rev()
        .find(|l| l.starts_with('['))
        .unwrap_or_else(|| {
            panic!(
                "no JSON from the harness:\n{stdout}\n{}",
                String::from_utf8_lossy(&out.stderr)
            )
        });
    let list: Vec<Value> = serde_json::from_str(last).unwrap();
    let mut map = serde_json::Map::new();
    for r in list {
        map.insert(r["name"].as_str().unwrap().to_string(), r);
    }
    Value::Object(map)
}

fn names(r: &Value) -> Vec<String> {
    let mut v: Vec<String> = r["tasks"].as_object().unwrap().keys().cloned().collect();
    v.sort();
    v
}

fn calls(r: &Value) -> Vec<String> {
    r["calls"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap().to_string())
        .collect()
}

fn rules(r: &Value) -> Vec<String> {
    r["rules"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap().to_string())
        .collect()
}

#[test]
fn the_script_parses_without_errors() {
    let dir = std::env::temp_dir().join(format!(
        "codehop-autostart-{}",
        crate::util::random_token(6)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let script = super::write_script(&dir).unwrap();
    let cmd = format!(
        "$e=$null;[void][System.Management.Automation.Language.Parser]::ParseFile('{}',[ref]$null,[ref]$e);if($e){{$e|Out-String;exit 1}}",
        script.display().to_string().replace('\'', "''")
    );
    let out = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &cmd])
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
}

#[test]
fn migrates_to_codehop_replaces_the_node_task_and_is_safe_to_run_twice() {
    let r = run_harness();

    // first run: old task stopped and removed, its companion processes ended, new task registered and started
    let m = &r["migrate"];
    assert_eq!(names(m), ["Codehop", "Other"]);
    assert_eq!(m["tasks"]["Codehop"], "Running");
    assert_eq!(m["tasks"]["Other"], "Ready");
    assert_eq!(rules(m), ["Codehop companion"]);
    let c = calls(m);
    for want in [
        "stop:Code Autofill",
        "unregister:Code Autofill",
        "kill:101",
        "kill:102",
        "kill:301",
    ] {
        assert!(c.contains(&want.to_string()), "{want} missing in {c:?}");
    }
    for unwanted in ["kill:201", "kill:202", "kill:401"] {
        assert!(
            !c.contains(&unwanted.to_string()),
            "unrelated process killed: {c:?}"
        );
    }
    let pos = |x: &str| c.iter().position(|y| y == x).unwrap();
    assert!(pos("unregister:Code Autofill") < pos("register:Codehop"));
    // the task runs this program hidden, with its own log
    let action = &m["action"];
    assert_eq!(action["Execute"], "powershell.exe");
    let arg = action["Argument"].as_str().unwrap();
    assert!(arg.contains("-WindowStyle Hidden"), "{arg}");
    assert!(
        arg.contains(r"& 'C:\Program Files\Henrik''s Codehop\codehop-companion.exe' run --log; exit $LASTEXITCODE"),
        "{arg}"
    );
    assert_eq!(
        action["WorkingDirectory"],
        r"C:\Program Files\Henrik's Codehop"
    );

    // second run: nothing to migrate, nothing stopped, still exactly one task
    let s = &r["second-run"];
    assert_eq!(names(s), ["Codehop", "Other"]);
    assert_eq!(rules(s), ["Codehop companion"]);
    let c = calls(s);
    assert!(
        !c.iter().any(|x| x.starts_with("stop")
            || x.starts_with("unregister")
            || x.starts_with("kill")
            || x.starts_with("fw-")),
        "{c:?}"
    );

    // a "Codehop" task that still starts the Node.js companion is stopped and replaced
    let n = &r["node-task"];
    assert_eq!(names(n), ["Codehop"]);
    assert_eq!(n["tasks"]["Codehop"], "Running");
    let c = calls(n);
    for want in [
        "stop:Codehop",
        "unregister:Codehop",
        "kill:101",
        "kill:102",
        "register:Codehop",
        "start:Codehop",
    ] {
        assert!(c.contains(&want.to_string()), "{want} missing in {c:?}");
    }
    assert!(n["args"]["Codehop"].as_str().unwrap().contains("run --log"));

    // both firewall rules present: the old one is removed
    assert_eq!(rules(&r["both-rules"]), ["Codehop companion"]);
    assert!(calls(&r["both-rules"]).contains(&"fw-remove:Code Autofill".to_string()));

    // without admin rights the rule is left alone and the command to run is printed
    let na = &r["not-admin"];
    assert_eq!(rules(na), ["Code Autofill"]);
    assert!(na["output"].as_str().unwrap().contains(
        "Set-NetFirewallRule -DisplayName 'Code Autofill' -NewDisplayName 'Codehop companion'"
    ));
    assert_eq!(names(na), ["Codehop"]);

    // -WhatIf changes nothing
    let w = &r["whatif"];
    assert!(calls(w).is_empty(), "{:?}", calls(w));
    assert_eq!(names(w), ["Code Autofill"]);
    assert_eq!(rules(w), ["Code Autofill"]);

    // -Remove removes the new and the old task
    assert!(names(&r["remove"]).is_empty());

    // fresh install: one task, no firewall rule created
    let f = &r["fresh"];
    assert_eq!(names(f), ["Codehop"]);
    assert!(rules(f).is_empty());
    assert!(
        !calls(f)
            .iter()
            .any(|x| x.starts_with("stop") || x.starts_with("unregister") || x.starts_with("kill"))
    );
}
