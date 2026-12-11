<#
.SYNOPSIS
  Mede um programa somando todos os processos dele (para comparar com os concorrentes).

.DESCRIPTION
  Programas feitos com WebView2/Electron/Tauri (como o Seelen UI) espalham a memória em
  vários processos filhos (msedgewebview2.exe etc.). Este script soma a RAM privada
  ("Working Set - Private", a coluna "Memória" do Gerenciador de Tarefas) e a CPU do
  processo principal e de todos os descendentes dele, a cada -Intervalo segundos.
  Salva um CSV em medicoes\ e mostra média, pico e final, como o medir.ps1.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\medir-arvore.ps1 -Processo seelen-ui -Minutos 10
  powershell -ExecutionPolicy Bypass -File scripts\medir-arvore.ps1 -Processo vitral -Minutos 10
#>
param(
    [Parameter(Mandatory = $true)][string]$Processo,
    [double]$Minutos = 10,
    [double]$Intervalo = 2,
    [string]$Rotulo = ""
)
$ErrorActionPreference = "Stop"
$raiz = Split-Path -Parent $PSScriptRoot
$pasta = Join-Path $raiz "medicoes"
New-Item -ItemType Directory -Force $pasta | Out-Null
$nucleos = [Environment]::ProcessorCount

$raizes = @(Get-Process -Name $Processo -ErrorAction SilentlyContinue | ForEach-Object { $_.Id })
if ($raizes.Count -eq 0) { throw "Processo '$Processo' não encontrado. Abra o programa antes de medir." }

# Processo principal + todos os descendentes (filhos, netos...).
function Get-Arvore {
    $todos = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, Name
    $ids = New-Object System.Collections.Generic.HashSet[int]
    foreach ($r in $raizes) { [void]$ids.Add($r) }
    do {
        $antes = $ids.Count
        foreach ($p in $todos) { if ($ids.Contains([int]$p.ParentProcessId)) { [void]$ids.Add([int]$p.ProcessId) } }
    } while ($ids.Count -ne $antes)
    return @($todos | Where-Object { $ids.Contains([int]$_.ProcessId) })
}

$carimbo = Get-Date -Format "yyyy-MM-dd_HH-mm-ss"
$nome = if ($Rotulo) { "$Processo-arvore-$Rotulo-$carimbo" } else { "$Processo-arvore-$carimbo" }
$csv = Join-Path $pasta "$nome.csv"
$amostras = New-Object System.Collections.Generic.List[object]
$cpuAntes = @{}
$relogio = [System.Diagnostics.Stopwatch]::StartNew()
$tAntes = 0.0
$fim = (Get-Date).AddMinutes($Minutos)
Write-Host "Medindo '$Processo' e os processos filhos por $Minutos min..."
while ((Get-Date) -lt $fim) {
    Start-Sleep -Milliseconds ([int]($Intervalo * 1000))
    $arvore = @(Get-Arvore)
    if ($arvore.Count -eq 0) { Write-Warning "O programa fechou."; break }
    $t = $relogio.Elapsed.TotalMilliseconds
    $ram = 0.0; $cpuMs = 0.0
    $perf = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process | Select-Object IDProcess, WorkingSetPrivate
    $porId = @{}; foreach ($q in $perf) { $porId[[int]$q.IDProcess] = [double]$q.WorkingSetPrivate }
    $novo = @{}
    foreach ($p in $arvore) {
        $id = [int]$p.ProcessId
        if ($porId.ContainsKey($id)) { $ram += $porId[$id] / 1MB }
        $gp = Get-Process -Id $id -ErrorAction SilentlyContinue
        if ($gp) {
            $ms = $gp.TotalProcessorTime.TotalMilliseconds
            $novo[$id] = $ms
            if ($cpuAntes.ContainsKey($id)) { $cpuMs += $ms - $cpuAntes[$id] }
        }
    }
    $cpuPct = if ($tAntes -gt 0) { 100.0 * $cpuMs / (($t - $tAntes) * $nucleos) } else { 0.0 }
    $cpuAntes = $novo; $tAntes = $t
    $amostras.Add([pscustomobject]@{ segundos = [math]::Round($t / 1000, 1); processos = $arvore.Count; ram_mb = [math]::Round($ram, 2); cpu_pct = [math]::Round($cpuPct, 3) })
}
$amostras | Export-Csv -Path $csv -NoTypeInformation -Encoding UTF8
$v = $amostras | Select-Object -Skip 1
if ($v.Count -eq 0) { throw "Sem amostras suficientes." }
$ramM = ($v | Measure-Object ram_mb -Average -Maximum); $cpuM = ($v | Measure-Object cpu_pct -Average -Maximum)
Write-Host ""
Write-Host ("RAM privada (soma de {0} processos): média {1:N1} MB, pico {2:N1} MB, final {3:N1} MB" -f $v[-1].processos, $ramM.Average, $ramM.Maximum, $v[-1].ram_mb)
Write-Host ("CPU: média {0:N3}%, pico {1:N2}%" -f $cpuM.Average, $cpuM.Maximum)
Write-Host "CSV: $csv"
