# Monta o pacote MSIX do Vitral em target\msix\Vitral.msix.
#   powershell -ExecutionPolicy Bypass -File packaging\msix\montar.ps1
#   ... -Certificado C:\caminho\certificado.pfx -Senha xxx   (assina o pacote)
# Sem certificado o pacote sai sem assinatura: serve para a Loja (que assina) ou para
# instalar em modo desenvolvedor com instalar-teste.ps1.
param(
    [string]$Certificado = "",
    [string]$Senha = "",
    [string]$Editor = "",
    [switch]$SemCompilar
)
$ErrorActionPreference = "Stop"
$raiz = Resolve-Path "$PSScriptRoot\..\.."
$sdk = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin" -Directory | Where-Object { Test-Path "$($_.FullName)\x64\makeappx.exe" } | Sort-Object Name | Select-Object -Last 1
if (-not $sdk) { throw "Windows SDK não encontrado (precisa do makeappx.exe)." }
$bin = "$($sdk.FullName)\x64"

if (-not $SemCompilar) {
    Push-Location $raiz
    cargo build --release -p vitral -p vitral-guard
    if ($LASTEXITCODE -ne 0) { Pop-Location; throw "a compilação falhou" }
    Pop-Location
}

# Versão do Cargo.toml (x.y.z) vira x.y.z.0 no pacote.
$versao = (Select-String -Path "$raiz\Cargo.toml" -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value + ".0"

$palco = "$raiz\target\msix\pacote"
if (Test-Path $palco) { Remove-Item $palco -Recurse -Force }
New-Item -ItemType Directory -Force "$palco\Assets" | Out-Null
Copy-Item "$raiz\target\release\vitral.exe", "$raiz\target\release\vitral-guard.exe" $palco
Copy-Item "$PSScriptRoot\Assets\*" "$palco\Assets"

$manifesto = Get-Content "$PSScriptRoot\AppxManifest.xml" -Raw -Encoding UTF8
$manifesto = $manifesto -replace 'Version="[0-9.]+" ProcessorArchitecture', "Version=""$versao"" ProcessorArchitecture"
if ($Editor) { $manifesto = $manifesto -replace 'Publisher="[^"]*"', "Publisher=""$Editor""" }
[IO.File]::WriteAllText("$palco\AppxManifest.xml", $manifesto, (New-Object Text.UTF8Encoding $false))

$saida = "$raiz\target\msix\Vitral.msix"
& "$bin\makeappx.exe" pack /o /d $palco /p $saida
if ($LASTEXITCODE -ne 0) { throw "makeappx falhou" }

if ($Certificado) {
    & "$bin\signtool.exe" sign /fd SHA256 /a /f $Certificado /p $Senha $saida
    if ($LASTEXITCODE -ne 0) { throw "a assinatura falhou" }
}
Write-Host "Pacote pronto: $saida (versão $versao)"
