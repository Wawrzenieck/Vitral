# Instala o Vitral "solto" (sem assinatura) para testar o pacote neste PC.
# Precisa do Modo de desenvolvedor ligado: Configurações > Atualização e Segurança >
# Para desenvolvedores > Modo de desenvolvedor (no Windows 11: Sistema > Para desenvolvedores).
# Antes, rode montar.ps1. Para remover: Get-AppxPackage Vitral | Remove-AppxPackage
$ErrorActionPreference = "Stop"
$palco = Resolve-Path "$PSScriptRoot\..\..\target\msix\pacote"
Add-AppxPackage -Register "$palco\AppxManifest.xml"
Write-Host "Instalado. Abra o Vitral pelo menu Iniciar."
