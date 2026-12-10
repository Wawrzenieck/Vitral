<#
.SYNOPSIS
  Mede a RAM privada e o uso de CPU de um processo por alguns minutos.

.DESCRIPTION
  Lê "Working Set - Private" (a mesma coluna "Memória" do Gerenciador de Tarefas)
  e o tempo de CPU do processo a cada -Intervalo segundos. Salva um CSV em
  medicoes\ e mostra o resumo (média, pico e valor final).

  CPU em % da máquina inteira (100% = todos os núcleos ocupados), igual ao
  Gerenciador de Tarefas.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\medir.ps1 -Processo glass-lab -Minutos 10

.EXAMPLE
  # Abre o programa, mede e fecha no fim:
  powershell -ExecutionPolicy Bypass -File scripts\medir.ps1 -Iniciar target\release\glass-lab.exe -Argumentos "--quality alto" -Minutos 3 -Rotulo alto-parado
#>
param(
    [string]$Processo = "glass-lab",
    [double]$Minutos = 10,
    [double]$Intervalo = 2,
    [string]$Iniciar = "",
    [string]$Argumentos = "",
    [string]$Rotulo = "",
    [double]$Aquecimento = 5
)

$ErrorActionPreference = "Stop"
$raiz = Split-Path -Parent $PSScriptRoot
$pasta = Join-Path $raiz "medicoes"
New-Item -ItemType Directory -Force $pasta | Out-Null

$iniciado = $null
if ($Iniciar -ne "") {
    $exe = if ([System.IO.Path]::IsPathRooted($Iniciar)) { $Iniciar } else { Join-Path $raiz $Iniciar }
    if ($Argumentos -ne "") {
        $iniciado = Start-Process $exe -ArgumentList $Argumentos -PassThru
    } else {
        $iniciado = Start-Process $exe -PassThru
    }
    $Processo = [System.IO.Path]::GetFileNameWithoutExtension($exe)
    Start-Sleep -Seconds $Aquecimento
}

$proc = if ($iniciado) { Get-Process -Id $iniciado.Id } else { Get-Process -Name $Processo | Select-Object -First 1 }
if (-not $proc) { throw "Processo '$Processo' não encontrado." }
$pidAlvo = $proc.Id
$nucleos = [Environment]::ProcessorCount

function Get-PrivadaMB([int]$id) {
    $q = Get-CimInstance -ClassName Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess = $id"
    if (-not $q) { return $null }
    return [double]$q.WorkingSetPrivate / 1MB
}

$carimbo = Get-Date -Format "yyyy-MM-dd_HH-mm-ss"
$nome = if ($Rotulo -ne "") { "$Processo-$Rotulo-$carimbo" } else { "$Processo-$carimbo" }
$csv = Join-Path $pasta "$nome.csv"

$amostras = New-Object System.Collections.Generic.List[object]
$fim = (Get-Date).AddMinutes($Minutos)
$cpuAntes = $proc.TotalProcessorTime.TotalMilliseconds
$relogio = [System.Diagnostics.Stopwatch]::StartNew()
$tAntes = 0.0

Write-Host "Medindo '$Processo' (PID $pidAlvo) por $Minutos min, a cada $Intervalo s..."
while ((Get-Date) -lt $fim) {
    Start-Sleep -Milliseconds ([int]($Intervalo * 1000))
    $p = Get-Process -Id $pidAlvo -ErrorAction SilentlyContinue
    if (-not $p) { Write-Warning "O processo terminou antes do fim da medição."; break }
    $p.Refresh()
    $t = $relogio.Elapsed.TotalMilliseconds
    $cpu = $p.TotalProcessorTime.TotalMilliseconds
    $cpuPct = 100.0 * ($cpu - $cpuAntes) / (($t - $tAntes) * $nucleos)
    $cpuAntes = $cpu; $tAntes = $t
    $ram = Get-PrivadaMB $pidAlvo
    if ($null -eq $ram) { break }
    $amostras.Add([pscustomobject]@{
        segundos       = [math]::Round($t / 1000, 1)
        ram_privada_mb = [math]::Round($ram, 2)
        working_set_mb = [math]::Round($p.WorkingSet64 / 1MB, 2)
        cpu_pct        = [math]::Round($cpuPct, 3)
        threads        = $p.Threads.Count
        handles        = $p.HandleCount
    })
}

if ($iniciado -and -not $iniciado.HasExited) {
    Stop-Process -Id $iniciado.Id -Force
}

if ($amostras.Count -eq 0) { throw "Nenhuma amostra coletada." }
$amostras | Export-Csv -NoTypeInformation -Encoding UTF8 $csv

$ram = $amostras | Measure-Object ram_privada_mb -Average -Maximum
$cpu = $amostras | Measure-Object cpu_pct -Average -Maximum
$ultimo = $amostras[$amostras.Count - 1]
$primeiro = $amostras[0]

$resumo = [pscustomobject]@{
    rotulo            = $(if ($Rotulo) { $Rotulo } else { $Processo })
    minutos           = [math]::Round($ultimo.segundos / 60, 1)
    amostras          = $amostras.Count
    ram_media_mb      = [math]::Round($ram.Average, 1)
    ram_pico_mb       = [math]::Round($ram.Maximum, 1)
    ram_inicio_mb     = $primeiro.ram_privada_mb
    ram_final_mb      = $ultimo.ram_privada_mb
    cpu_media_pct     = [math]::Round($cpu.Average, 3)
    cpu_pico_pct      = [math]::Round($cpu.Maximum, 2)
    threads_final     = $ultimo.threads
    handles_final     = $ultimo.handles
    csv               = $csv
}
$resumo | Format-List
$resumo | ConvertTo-Json -Compress | Add-Content -Encoding UTF8 (Join-Path $pasta "resumos.jsonl")
