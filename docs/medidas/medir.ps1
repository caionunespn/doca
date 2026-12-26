<#
Mede a Doca neste computador e escreve uma tabela em Markdown. Leva cerca de um minuto.
  powershell -ExecutionPolicy Bypass -File docs\medidas\medir.ps1 [-Tela]
Sem -Tela, só observa por 30 s a Doca que já está aberta: deixe o computador quieto.
Com -Tela, também compila e abre os exemplos da dock e do launchpad, que aparecem na tela por uns segundos.
O que não mede: quadros por segundo, que pedem administrador, e o tempo até a imagem chegar ao monitor.
#>
param([switch]$Tela, [int]$Segundos = 30, [int]$Vezes = 5)
$ErrorActionPreference = 'Stop'
$inv = [Globalization.CultureInfo]::InvariantCulture
function Meio($v) { $o = @($v | Sort-Object); $o[[math]::Floor(($o.Count - 1) / 2)] }
function Num($n, $f = '0.0') { ([double]$n).ToString($f, $inv) }
$linhas = @()

$d = @(Get-Process doca -ErrorAction SilentlyContinue)
if (-not $d) { throw 'Abra a Doca antes de medir.' }
$exe = $d[0].Path
$t = [Diagnostics.Stopwatch]::StartNew()
$cpu = ($d | ForEach-Object { $_.TotalProcessorTime.TotalMilliseconds } | Measure-Object -Sum).Sum
$mem = while ($t.Elapsed.TotalSeconds -lt $Segundos) {
    Start-Sleep -Milliseconds 1000
    $d.Refresh()
    ($d | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB
}
$gasto = ($d | ForEach-Object { $_.TotalProcessorTime.TotalMilliseconds } | Measure-Object -Sum).Sum - $cpu
$linhas += "| Private memory, idle | $(Num (Meio $mem)) MB |"
$linhas += "| CPU, idle | $(Num ($gasto / $t.Elapsed.TotalMilliseconds * 100) '0.00')% of one core |"
$linhas += "| Size of ``doca.exe`` | $(Num ((Get-Item $exe).Length / 1MB)) MB |"

if ($Tela) {
    Push-Location (Join-Path $PSScriptRoot '..\..')
    try {
        cargo build -q --release --locked -p doca-dock -p doca-launchpad --examples
        if ($LASTEXITCODE) { throw 'não compilou' }
        # O Rust escreve 1.2ms, 950µs ou 1.1s.
        function Tempos($nome, $duracao, $marca) {
            foreach ($i in 1..$Vezes) {
                $saida = & "target\release\examples\$nome.exe" $duracao | Out-String
                if ($saida -notmatch "(?m)^$marca ([\d.]+)(\S*s)\s*$") { throw "$nome não disse o tempo" }
                [double]::Parse($Matches[1], $inv) * $(switch -Regex ($Matches[2]) { '^ms$' { 1 } '^s$' { 1000 } default { 0.001 } })
            }
        }
        $linhas += "| Build the dock | $(Num (Meio (Tempos 'dock' 1 'nova em'))) ms |"
        $linhas += "| Open the launchpad (120 apps) | $(Num (Meio (Tempos 'launchpad' 1 'abrir:'))) ms |"
    } finally { Pop-Location }
}

$so = Get-CimInstance Win32_OperatingSystem
$pc = Get-CimInstance Win32_Processor | Select-Object -First 1
$versao = (Get-Item $exe).VersionInfo.ProductVersion
if (-not $versao) { $versao = (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*' | Where-Object DisplayName -like 'Doca*').DisplayVersion }
"Doca $versao, $($pc.Name.Trim()), $(Num ($so.TotalVisibleMemorySize / 1MB) '0') GB, Windows $($so.BuildNumber). Median of $Vezes runs; $Segundos s of idle."
''
'| | |'
'| --- | --- |'
$linhas
