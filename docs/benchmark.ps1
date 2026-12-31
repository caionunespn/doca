<#
Measures Doca on this computer and writes a Markdown table. Takes about a minute.
  powershell -ExecutionPolicy Bypass -File docs\benchmark.ps1 [-Screen]
Without -Screen, it only watches the open Doca for 30 s: leave the computer alone.
With -Screen, it also builds and opens the dock and launchpad examples, which show for a few seconds.
Not measured: frames per second, which need admin rights, and the time until the picture reaches the monitor.
#>
param([switch]$Screen, [int]$Seconds = 30, [int]$Times = 5)
$ErrorActionPreference = 'Stop'
$inv = [Globalization.CultureInfo]::InvariantCulture
function Median($v) { $o = @($v | Sort-Object); $o[[math]::Floor(($o.Count - 1) / 2)] }
function Num($n, $f = '0.0') { ([double]$n).ToString($f, $inv) }
$lines = @()

$d = @(Get-Process doca -ErrorAction SilentlyContinue)
if (-not $d) { throw 'Open Doca before measuring.' }
$exe = $d[0].Path
$t = [Diagnostics.Stopwatch]::StartNew()
$cpu = ($d | ForEach-Object { $_.TotalProcessorTime.TotalMilliseconds } | Measure-Object -Sum).Sum
$mem = while ($t.Elapsed.TotalSeconds -lt $Seconds) {
    Start-Sleep -Milliseconds 1000
    $d.Refresh()
    ($d | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB
}
$spent = ($d | ForEach-Object { $_.TotalProcessorTime.TotalMilliseconds } | Measure-Object -Sum).Sum - $cpu
$lines += "| Private memory, idle | $(Num (Median $mem)) MB |"
$lines += "| CPU, idle | $(Num ($spent / $t.Elapsed.TotalMilliseconds * 100) '0.00')% of one core |"
$lines += "| Size of ``doca.exe`` | $(Num ((Get-Item $exe).Length / 1MB)) MB |"

if ($Screen) {
    Push-Location (Join-Path $PSScriptRoot '..')
    try {
        cargo build -q --release --locked -p doca-dock -p doca-launchpad --examples
        if ($LASTEXITCODE) { throw 'the build failed' }
        # Rust writes 1.2ms, 950µs or 1.1s.
        function Timings($name, $duration, $mark) {
            foreach ($i in 1..$Times) {
                $output = & "target\release\examples\$name.exe" $duration | Out-String
                if ($output -notmatch "(?m)^$mark ([\d.]+)(\S*s)\s*$") { throw "$name did not say the time" }
                [double]::Parse($Matches[1], $inv) * $(switch -Regex ($Matches[2]) { '^ms$' { 1 } '^s$' { 1000 } default { 0.001 } })
            }
        }
        $lines += "| Build the dock | $(Num (Median (Timings 'dock' 1 'new one in'))) ms |"
        $lines += "| Open the launchpad (120 apps) | $(Num (Median (Timings 'launchpad' 1 'open:'))) ms |"
    } finally { Pop-Location }
}

$so = Get-CimInstance Win32_OperatingSystem
$pc = Get-CimInstance Win32_Processor | Select-Object -First 1
$version = (Get-Item $exe).VersionInfo.ProductVersion
if (-not $version) { $version = (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*' | Where-Object DisplayName -like 'Doca*').DisplayVersion }
"Doca $version, $($pc.Name.Trim()), $(Num ($so.TotalVisibleMemorySize / 1MB) '0') GB, Windows $($so.BuildNumber). Median of $Times runs; $Seconds s of idle."
''
'| | |'
'| --- | --- |'
$lines
