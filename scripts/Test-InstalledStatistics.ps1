# Run with Windows PowerShell (UI Automation) against an installed YuuTerm.
param([string]$BinaryPath = "$env:LOCALAPPDATA/YuuTerm/yuuterm-desktop.exe")
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$root = Split-Path $PSScriptRoot -Parent
$fixturePath = Join-Path $root 'target/debug/examples/ui_fixture.exe'
$binary = (Resolve-Path -LiteralPath $BinaryPath).Path
if (Test-Path (Join-Path (Split-Path $binary) 'yuuterm.portable')) {
    throw 'This check requires the installed application'
}
$dir = (New-Item -ItemType Directory -Path (Join-Path $root ('target/installed-statistics-' + [guid]::NewGuid()))).FullName
$names = 'APPDATA', 'LOCALAPPDATA', 'WEBVIEW2_USER_DATA_FOLDER', 'YUUTERM_FIXTURE_STATS_TIMEOUT'
$saved = @{}
foreach ($name in $names) { $saved[$name] = [Environment]::GetEnvironmentVariable($name, 'Process') }
$fixture = $app = $null
function Wait-For($description, [scriptblock]$probe, $seconds = 20) {
    $end = [DateTime]::UtcNow.AddSeconds($seconds)
    do {
        $value = & $probe
        if ($value) { return $value }
        if (($app -and $app.HasExited) -or ($fixture -and $fixture.HasExited)) { break }
        Start-Sleep -Milliseconds 150
    } while ([DateTime]::UtcNow -lt $end)
    throw "Deadline waiting for $description"
}
function Elements($type) {
    $condition = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::ControlTypeProperty, $type)
    $win.FindAll('Descendants', $condition)
}
function Press($button) { $button.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke() }
try {
    $env:YUUTERM_FIXTURE_STATS_TIMEOUT = '1'
    $samples = Join-Path $dir 'samples.txt'
    $fixture = Start-Process $fixturePath -ArgumentList ('"' + $dir + '" 160') -WindowStyle Hidden -PassThru -RedirectStandardOutput $samples
    $null = Wait-For 'loopback SSH fixture' { Test-Path "$dir/profile.json" }
    $profile = Get-Content "$dir/profile.json" -Raw | ConvertFrom-Json
    if ($profile.host -ne '127.0.0.1') { throw 'Expected an isolated loopback profile' }
    $env:APPDATA = "$dir/AppData"
    $env:LOCALAPPDATA = "$dir/LocalAppData"
    $env:WEBVIEW2_USER_DATA_FOLDER = "$dir/WebView"
    $data = New-Item "$env:LOCALAPPDATA/YuuTerm" -ItemType Directory -Force
    Copy-Item "$dir/host-keys.json" $data
    $prefs = @{version=1; mocha=$false; font_size=14; profiles=@($profile); update_check=$false}
    [IO.File]::WriteAllText("$data/settings.json", ($prefs | ConvertTo-Json -Depth 20))
    $app = Start-Process $binary -WindowStyle Hidden -PassThru
    $hwnd = Wait-For 'isolated application window' {
        if (Test-Path "$data/instance.lock") {
            $stream = [IO.File]::Open("$data/instance.lock", 'Open', 'Read', 'ReadWrite')
            try {
                $bytes = New-Object byte[] 32
                if ($stream.Read($bytes, 0, 32) -ge 24) { [BitConverter]::ToInt64($bytes, 16) }
            } finally { $stream.Dispose() }
        }
    }
    $win = [Windows.Automation.AutomationElement]::FromHandle([intptr]$hwnd)
    if ($win.Current.ProcessId -ne $app.Id) { throw 'Unexpected application window' }
    $buttonType = [Windows.Automation.ControlType]::Button
    $layout = Wait-For 'workspace layout menu' {
        $welcome = Elements $buttonType | Where-Object { $_.Current.Name -eq 'Got it' } | Select-Object -First 1
        if ($welcome) { Press $welcome; return }
        $win.FindAll('Descendants', [Windows.Automation.Condition]::TrueCondition) |
            Where-Object { $_.Current.Name -eq 'Workspace layout' } | Select-Object -First 1
    }
    try { $layout.GetCurrentPattern([Windows.Automation.ExpandCollapsePattern]::Pattern).Expand() }
    catch { Press $layout }
    Press (Wait-For 'two-pane layout' { Elements $buttonType | Where-Object { $_.Current.Name -match 'Two panes' } | Select-Object -First 1 })
    Press (Wait-For 'loopback connection choice' {
        $choices = @(Elements $buttonType | Where-Object { $_.Current.Name -match 'SSH protocol fixture' })
        if ($choices.Count -ge 2) { $choices[-1] }
    })
    function StatusText { (Elements ([Windows.Automation.ControlType]::Text) | ForEach-Object { $_.Current.Name }) -join ' ' }
    $null = Wait-For 'first sample' { (StatusText) -match 'fixture-host' }
    $null = Wait-For 'timeout feedback' { (StatusText) -match 'Stats unavailable:\s+Statistics request timed out' } 55
    $null = Wait-For 'recovered sample' { (StatusText) -match 'fixture-host' } 30
    $lines = Get-Content $samples
    if ($lines -notcontains 'Statistics sample 5' -or @($lines -eq 'Statistics sample 1').Count -ne 1) {
        throw 'Statistics did not recover on the same connection'
    }
    [pscustomobject]@{Passed=$true; Version=(Get-Item $binary).VersionInfo.ProductVersion; Timeouts=3; Reconnected=$false}
} finally {
    if ($app -and !$app.HasExited) { $null = $app.CloseMainWindow(); if (!$app.WaitForExit(3000)) { $app.Kill(); $app.WaitForExit() } }
    if ($fixture -and !$fixture.HasExited) { $fixture.Kill(); $fixture.WaitForExit() }
    foreach ($name in $names) { [Environment]::SetEnvironmentVariable($name, $saved[$name], 'Process') }
}
