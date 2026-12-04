<#
.SYNOPSIS
  Reproducible performance numbers for the Android app: APK and dex size, cold start, memory, main-thread cost of
  the visible screen, and optionally the background cost of SyncService.

.DESCRIPTION
  Runs against the emulator only (adb -e), never against a physical device. Start one first, for example:
    & "$env:LOCALAPPDATA\Android\Sdk\emulator\emulator.exe" -avd CodeAutofill_Test -no-window -no-snapshot -gpu swiftshader_indirect
  The app is uninstalled and installed again with all runtime permissions granted (-g), so every run starts from
  the same clean state (no accounts, not paired). Build the APK first (.\gradlew.bat assembleRelease).

  Sizes:      APK bytes, dex bytes, classes and method ids (dexdump from the newest SDK build-tools), resources.arsc.
  Startup:    one discarded launch, then -Runs times: am force-stop + am start -W; median, min and max of TotalTime.
              -Compile speed-profile compiles the app with only the profile shipped in the APK (the state after the
              background dexopt that follows profileinstaller); 'installed' measures it as adb installed it;
              'speed' compiles all code ahead of time, the upper bound of what a Baseline Profile can gain.
              The status line shows what ART really did: 'verify' after speed-profile means the profile was
              not installed (profileinstaller answers result 3, unsupported ART version, on API levels newer
              than it knows).
  Memory:     dumpsys meminfo TOTAL PSS, 5 s after the last start.
  Tick:       CPU time (schedstat) and wake-ups (voluntary context switches) per app thread while the main screen
              stays visible for -TickSeconds (its one-second tick, including the RenderThread work it causes).
  StrictMode: with -StrictMode the debug APK (which turns StrictMode on, see src/debug) is installed last and the
              main-thread disk and network violations of one cold start plus 10 s are counted from logcat.
  Background: with -BackgroundMinutes > 0 the app is paired with tools/fake-companion.js (needs node; listens on
              127.0.0.1, the emulator reaches it as 10.0.2.2) and sent to the home screen; then CPU time and wake-ups
              of every app thread are read over that many minutes with the screen on, and again with the screen off.

.EXAMPLE
  .\tools\measure-startup.ps1
  .\tools\measure-startup.ps1 -Compile speed-profile -BackgroundMinutes 3
#>
param(
    [string]$Apk = "$env:LOCALAPPDATA\Builds\code-autofill\app\outputs\apk\release\app-release.apk",
    [string]$DebugApk = "$env:LOCALAPPDATA\Builds\code-autofill\app\outputs\apk\debug\app-debug.apk",
    [int]$Runs = 10,
    [ValidateSet('installed', 'speed-profile', 'speed')][string]$Compile = 'installed',
    [int]$TickSeconds = 60,
    [int]$BackgroundMinutes = 0,
    [switch]$StrictMode,
    [int]$CompanionPort = 47999
)

# Not 'Stop': Windows PowerShell 5.1 turns any stderr line of a native command into a terminating error
$ErrorActionPreference = 'Continue'
$pkg = 'click.henrik.codeautofill'
$sdk = Join-Path $env:LOCALAPPDATA 'Android\Sdk'
$adb = Join-Path $sdk 'platform-tools\adb.exe'
$buildTools = Get-ChildItem (Join-Path $sdk 'build-tools') -Directory | Sort-Object { [version]($_.Name -replace '[^0-9.]', '') } | Select-Object -Last 1
$dexdump = Join-Path $buildTools.FullName 'dexdump.exe'
Add-Type -AssemblyName System.IO.Compression.FileSystem

function Invoke-Adb([string[]]$a) {
    # Emulator only: -e refuses to talk to a physical device
    $out = & $adb -e @a 2>$null
    if ($LASTEXITCODE -ne 0) { throw "adb -e $($a -join ' ') failed" }
    return $out
}
function Sh([string]$cmd) { return Invoke-Adb @('shell', $cmd) }
function Median([double[]]$v) {
    $s = $v | Sort-Object
    $n = $s.Count
    if ($n % 2 -eq 1) { return $s[($n - 1) / 2] }
    return ($s[$n / 2 - 1] + $s[$n / 2]) / 2
}

# ------------------------------------------------------------------ Sizes

function Get-ApkStats([string]$path) {
    if (-not (Test-Path $path)) { return $null }
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ("dex-" + [guid]::NewGuid())
    New-Item -ItemType Directory $tmp | Out-Null
    try {
        $zip = [IO.Compression.ZipFile]::OpenRead($path)
        $dexBytes = 0; $methods = 0; $classes = 0; $arsc = 0
        try {
            foreach ($e in $zip.Entries) {
                if ($e.FullName -eq 'resources.arsc') { $arsc = $e.Length }
                if ($e.FullName -match '^classes\d*\.dex$') {
                    $dexBytes += $e.Length
                    $f = Join-Path $tmp $e.FullName
                    [IO.Compression.ZipFileExtensions]::ExtractToFile($e, $f)
                    $hdr = & $dexdump -f $f 2>$null
                    $methods += [int](($hdr | Select-String 'method_ids_size\s*:\s*(\d+)').Matches[0].Groups[1].Value)
                    $classes += [int](($hdr | Select-String 'class_defs_size\s*:\s*(\d+)').Matches[0].Groups[1].Value)
                }
            }
        } finally { $zip.Dispose() }
        return [pscustomobject]@{ Apk = (Get-Item $path).Length; Dex = $dexBytes; Classes = $classes; Methods = $methods; Arsc = $arsc }
    } finally { Remove-Item -Recurse -Force $tmp }
}

Write-Host "== Sizes (dexdump from build-tools $($buildTools.Name))"
foreach ($p in @(@('release', $Apk), @('debug', $DebugApk))) {
    $s = Get-ApkStats $p[1]
    if ($s) {
        '{0,-8} apk {1,10:N0} B   dex {2,10:N0} B   classes {3,5}   methods {4,6}   resources.arsc {5,8:N0} B' -f $p[0], $s.Apk, $s.Dex, $s.Classes, $s.Methods, $s.Arsc
    }
}
if (-not (Test-Path $Apk)) { throw "APK not found: $Apk (build it with .\gradlew.bat assembleRelease)" }

# ------------------------------------------------------------------ Install

if ((Invoke-Adb @('get-state')) -ne 'device') { throw 'No emulator (adb -e) is running' }
Write-Host "`n== Device: $((Sh 'getprop ro.product.model')) API $((Sh 'getprop ro.build.version.sdk'))"
& $adb -e uninstall $pkg 2>$null | Out-Null
Invoke-Adb @('install', '-g', $Apk) | Out-Null
Sh "cmd notification allow_listener $pkg 2>/dev/null; true" | Out-Null

$component = "$pkg/.MainActivity"
function Start-Cold {
    Sh "am force-stop $pkg" | Out-Null
    Start-Sleep -Milliseconds 800
    $out = Sh "am start -W -n $component"
    $m = ($out | Select-String 'TotalTime:\s*(\d+)')
    if (-not $m) { throw "am start gave no TotalTime: $out" }
    return [int]$m.Matches[0].Groups[1].Value
}

Start-Cold | Out-Null # first launch: profileinstaller, first dex verification; not counted
if ($Compile -eq 'speed-profile') {
    # As Macrobenchmark's CompilationMode.Partial does: forget what the first launch profiled, install only the
    # profile shipped in the APK (assets/dexopt/baseline.prof) through profileinstaller, then compile with it
    Sh "cmd package compile --reset $pkg" | Out-Null
    Sh "am broadcast -a androidx.profileinstaller.action.INSTALL_PROFILE $pkg/androidx.profileinstaller.ProfileInstallReceiver" | Out-Null
    Start-Sleep -Seconds 2
    Sh "am force-stop $pkg" | Out-Null
    Sh "cmd package compile -f -m speed-profile $pkg" | Out-Null
}
if ($Compile -eq 'speed') {
    # Everything compiled ahead of time: the upper bound of what any Baseline Profile could gain
    Sh "cmd package compile -f -m speed $pkg" | Out-Null
}
$filter = (Sh "dumpsys package dexopt" | Select-String "\[$pkg\]" -Context 0, 6 | Out-String) -replace '\s+', ' '
$filter = ([regex]::Match($filter, 'status=([^\s\]]+)')).Groups[1].Value

# ------------------------------------------------------------------ Cold start

$times = @()
for ($i = 1; $i -le $Runs; $i++) { $times += Start-Cold }
Write-Host "`n== Cold start ($Runs runs, compile '$Compile', dexopt status $filter)"
'TotalTime ms: median {0}  min {1}  max {2}  all [{3}]' -f (Median $times), ($times | Measure-Object -Minimum).Minimum, ($times | Measure-Object -Maximum).Maximum, ($times -join ', ')

Start-Sleep -Seconds 5
$mem = Sh "dumpsys meminfo $pkg"
$pss = ($mem | Select-String 'TOTAL PSS:\s*(\d+)')
if (-not $pss) { $pss = ($mem | Select-String '^\s*TOTAL\s+(\d+)') }
'PSS after start: {0:N0} KB' -f [int]$pss.Matches[0].Groups[1].Value

# ------------------------------------------------------------------ Threads

# One line per thread: tid|name|voluntary context switches (= wake-ups)|CPU time in ns (schedstat).
# Pushed as a file: Windows PowerShell 5.1 mangles quotes inside arguments of native commands.
$threadsScript = @'
for t in /proc/$1/task/*; do
  echo "${t##*/}|$(cat $t/comm)|$(grep '^voluntary_ctxt_switches' $t/status | tr -dc 0-9)|$(cut -d' ' -f1 $t/schedstat)"
done
'@
$threadsFile = Join-Path ([IO.Path]::GetTempPath()) 'codehop-threads.sh'
[IO.File]::WriteAllText($threadsFile, ($threadsScript -replace "`r`n", "`n"))
Invoke-Adb @('push', $threadsFile, '/data/local/tmp/codehop-threads.sh') | Out-Null
function Get-Threads([string]$appPid) {
    $rows = @{}
    foreach ($l in (Sh "sh /data/local/tmp/codehop-threads.sh $appPid")) {
        $f = $l -split '\|'
        if ($f.Count -lt 4) { continue }
        $rows[$f[0]] = [pscustomobject]@{ Tid = $f[0]; Name = $f[1]; Wakeups = [long]$f[2]; CpuNs = [long]$f[3].Trim() }
    }
    return $rows
}
function Show-Delta($before, $after, [double]$minutes, [string]$filterName) {
    $rows = foreach ($k in $after.Keys) {
        $a = $after[$k]; $b = $before[$k]
        $w = $a.Wakeups - $(if ($b) { $b.Wakeups } else { 0 })
        $c = ($a.CpuNs - $(if ($b) { $b.CpuNs } else { 0 })) / 1e6
        if ($filterName -and $a.Name -notmatch $filterName) { continue }
        if ($w -eq 0 -and $c -eq 0) { continue }
        [pscustomobject]@{ Thread = $a.Name; 'Wakeups/min' = [math]::Round($w / $minutes, 1); 'CPU ms/min' = [math]::Round($c / $minutes, 1) }
    }
    $rows | Sort-Object 'Wakeups/min' -Descending | Format-Table -AutoSize | Out-String -Width 200 | Write-Host
    $tw = ($rows | Measure-Object 'Wakeups/min' -Sum).Sum; $tc = ($rows | Measure-Object 'CPU ms/min' -Sum).Sum
    'total: {0} wake-ups/min, {1} CPU ms/min' -f [math]::Round($tw, 1), [math]::Round($tc, 1)
}

if ($TickSeconds -gt 0) {
    Start-Cold | Out-Null
    Start-Sleep -Seconds 3
    $appPid = (Sh "pidof $pkg").Trim()
    $b = Get-Threads $appPid
    Start-Sleep -Seconds $TickSeconds
    $a = Get-Threads $appPid
    Write-Host "`n== Main screen visible for $TickSeconds s (all app threads; the first row named like the package is the main thread)"
    Show-Delta $b $a ($TickSeconds / 60.0) ''
}

# ------------------------------------------------------------------ Background (SyncService)

if ($BackgroundMinutes -gt 0) {
    $token = -join ((48..57) + (97..122) | Get-Random -Count 32 | ForEach-Object { [char]$_ })
    $node = (Get-Command node -ErrorAction Stop).Source
    $companion = Start-Process -FilePath $node -ArgumentList @((Join-Path $PSScriptRoot 'fake-companion.js'), $CompanionPort, $token) -PassThru -WindowStyle Hidden
    try {
        Start-Sleep -Seconds 1
        # Pair through the app's own link and confirm its dialog (positive button)
        Sh "am start -W -a android.intent.action.VIEW -d 'codeautofill://pair?url=http://10.0.2.2:$CompanionPort&token=$token' $pkg" | Out-Null
        Start-Sleep -Seconds 2
        Sh 'uiautomator dump /sdcard/ui.xml >/dev/null' | Out-Null
        $ui = (Sh 'cat /sdcard/ui.xml') -join ''
        $m = [regex]::Match($ui, 'resource-id="android:id/button1"[^>]*bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"')
        if (-not $m.Success) { throw 'Pairing dialog not found' }
        $x = ([int]$m.Groups[1].Value + [int]$m.Groups[3].Value) / 2; $y = ([int]$m.Groups[2].Value + [int]$m.Groups[4].Value) / 2
        Sh "input tap $x $y" | Out-Null
        Start-Sleep -Seconds 5
        Sh 'input keyevent KEYCODE_HOME' | Out-Null
        # Let the burst that opening the app started run out (2 minutes)
        Write-Host "`n== Background: waiting 130 s for the app's burst to end"
        Start-Sleep -Seconds 130
        $appPid = (Sh "pidof $pkg").Trim()
        foreach ($phase in @('on', 'off')) {
            if ($phase -eq 'off') { Sh 'input keyevent KEYCODE_SLEEP' | Out-Null; Start-Sleep -Seconds 5 }
            $b = Get-Threads $appPid
            Start-Sleep -Seconds ($BackgroundMinutes * 60)
            $a = Get-Threads $appPid
            Write-Host "`n== Background, screen $phase, $BackgroundMinutes min (paired, no mail accounts)"
            Show-Delta $b $a $BackgroundMinutes ''
        }
        Sh 'input keyevent KEYCODE_WAKEUP' | Out-Null
    } finally {
        Stop-Process -Id $companion.Id -ErrorAction SilentlyContinue
    }
}

# ------------------------------------------------------------------ StrictMode (debug build)

if ($StrictMode) {
    if (-not (Test-Path $DebugApk)) { throw "Debug APK not found: $DebugApk (.\gradlew.bat assembleDebug)" }
    & $adb -e uninstall $pkg 2>$null | Out-Null
    Invoke-Adb @('install', '-g', $DebugApk) | Out-Null
    Invoke-Adb @('logcat', '-c') | Out-Null
    Sh "am start -W -n $component" | Out-Null
    Start-Sleep -Seconds 10
    $log = Invoke-Adb @('logcat', '-d', '-s', 'StrictMode:D')
    Write-Host "`n== StrictMode (debug build, cold start + 10 s): main-thread violations by first app frame"
    $current = $null; $hits = @()
    foreach ($l in $log) {
        if ($l -match 'StrictMode policy violation.*?: (\S+)') { $current = $Matches[1]; continue }
        if ($current -and $l -match 'at (click\.henrik\.codeautofill\.\S+)') { $hits += "$current <- $($Matches[1])"; $current = $null }
    }
    'violations: {0}' -f ($log | Select-String 'StrictMode policy violation').Count
    $hits | Group-Object | ForEach-Object { '{0,3}  {1}' -f $_.Count, $_.Name }
}
