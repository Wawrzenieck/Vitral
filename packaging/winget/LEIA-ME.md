# Publicar no winget

1. Monte e assine o pacote: `powershell -ExecutionPolicy Bypass -File packaging\msix\montar.ps1 -Certificado <pfx> -Senha <senha> -Editor "CN=..."`
   (o `-Editor` tem de ser igual ao assunto do certificado). Se o pacote for para a Loja, a Loja assina e o link do winget pode apontar para a Loja (InstallerType `msstore`).
2. Hospede o `target\msix\Vitral.msix` num endereço público (por exemplo, uma "Release" do GitHub).
3. Preencha os campos `TROCAR` de `Vitral.Vitral.installer.yaml`:
   - `InstallerSha256`: `(Get-FileHash target\msix\Vitral.msix).Hash`
   - `SignatureSha256` e `PackageFamilyName`: `winget hash -m -f target\msix\Vitral.msix` mostra os dois.
4. Valide: `winget validate packaging\winget\manifesto`
5. Teste: `winget install -m packaging\winget\manifesto` (precisa de `winget settings --enable LocalManifestFiles`, uma vez, como administrador).
6. Envie os três arquivos para `manifests/v/Vitral/Vitral/<versão>/` em github.com/microsoft/winget-pkgs (com `wingetcreate submit` ou um pull request).
