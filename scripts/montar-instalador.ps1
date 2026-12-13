# Monta o instalador do Vitral: dist\Instalar Vitral.exe
# Uso: powershell -ExecutionPolicy Bypass -File scripts\montar-instalador.ps1
$ErrorActionPreference = "Stop"
Set-Location (Split-Path $PSScriptRoot -Parent)
# Compila tudo junto (o instalador leva dentro o vitral.exe e o vitral-guard.exe recém-compilados).
cargo build --release --workspace
if ($LASTEXITCODE -ne 0) { throw "a compilação falhou" }
New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item target\release\vitral-setup.exe "dist\Instalar Vitral.exe" -Force
$mb = [math]::Round((Get-Item "dist\Instalar Vitral.exe").Length / 1MB, 1)
Write-Host "Pronto: dist\Instalar Vitral.exe ($mb MB)"
