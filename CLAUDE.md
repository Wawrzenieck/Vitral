# Vitral — regras do projeto (valem em todas as sessões)

App para Windows 10 (2004/19041+) e 11, x64 (ARM64 depois): dock, barra superior, ilha dinâmica e a soma das funções de Dock Productivity, NotchPixel e Seelen UI, gastando menos RAM e CPU que todos.
O dono do projeto (Thiago) não programa: Claude escreve, compila, testa e explica **em português simples**, sempre com o comando exato quando ele precisar fazer algo.

O plano aprovado (arquitetura e fases) está em `docs/PLANO.md`. O documento original do pedido está em `docs/PEDIDO.md`.

## Prioridades (a de cima vence)
1. **RAM mínima**, mesmo com tudo ligado.
2. **Estabilidade:** nunca deixar o usuário sem barra de tarefas; nunca travar o Explorer.
3. **Visual:** vidro bonito e fluido na taxa do monitor.
4. **Funções:** todas as dos três concorrentes + diferenciais.

## Metas (memória privada — Private Working Set — do build release)
| Cenário | RAM | CPU parado |
|---|---|---|
| Núcleo (dock + barra + ilha), parado | ≤ 40 MB | < 0,5% |
| Todos os módulos (sem vídeo e navegador) | ≤ 80 MB | < 1% |
| Papel de parede em vídeo | + até 40 MB | pausa quando coberto |
| Módulo desligado | 0 MB | 0% |
Abrir em < 1 s; memória estável após 1 h. **Nunca aceitar piora de consumo sem avisar o Thiago.** Medir com `scripts/medir.ps1` e registrar em `BENCHMARKS.md`.

## Stack obrigatória
- Rust estável + crate `windows`. Renderização: D3D11 + D2D + DirectComposition + DirectWrite + WIC; shaders HLSL próprios compilados no build (fxc), embutidos no exe.
- **Proibido no núcleo:** WebView/WebView2, Electron, Tauri, .NET/WPF/WinUI, Qt, Flutter. Exceção: navegador rápido carrega WebView2 sob demanda e libera ao fechar.
- Um processo (`vitral.exe`) + vigia mínimo (`vitral-guard.exe`). Uma thread de UI/render + poucas de trabalho. Módulos só carregados quando ligados e liberados por completo quando desligados.
- Evitar dependências pesadas: rede via WinHTTP, imagens via WIC, texto via DirectWrite, sem tokio/reqwest/rustls, sem `image`.
- Configurações nativas (mesmo renderizador). Config em `%APPDATA%\Vitral\`, com backup.
- Idiomas: pt-BR, en, es, fr, it, ru, ja, zh-CN. Padrão: o idioma do Windows (inglês se não for um desses). Texto novo entra em `i18n_table.rs` e `i18n_more.rs`.
- Distribuição: MSIX (Store) + winget. **Sem admin no uso normal. Sem injeção de DLL no Explorer.**
- Detectar recursos em tempo de execução; alternativa no Win 10 para tudo que for só do 11.

## Robustez (obrigatória)
- Vigia restaura a barra do Windows se o app fechar/travar; também no panic hook, saída normal e atalho de emergência.
- Tratar `TaskbarCreated` (reinício do Explorer) sem duplicar.
- DPI Per-Monitor V2, monitores entrando/saindo, troca de resolução e rotação.
- Tela cheia/jogo: esconder/pausar efeitos. Modo de segurança após 2 falhas seguidas ao abrir.
- Logs locais com rotação (`%APPDATA%\Vitral\logs`, 3 × 1 MB).

## Visual
- "Vidro Líquido" é o nosso nome (nunca o nome da Apple). Captura: WGC sem borda no Win 11, Desktop Duplication no Win 10; nossas janelas com `WDA_EXCLUDEFROMCAPTURE`. Duas luzes configuráveis, níveis Baixo/Médio/Alto/Economia, opção de aparecer nos prints.
- Temas: Preto, Vidro, Vidro Líquido, Acrílico, Suave; claro/escuro/auto; destaque do papel de parede.

## Forma de trabalho
- Commit no git ao fim de cada etapa funcional. Ao fim de cada fase: build release, testes, `medir.ps1`, `BENCHMARKS.md`, lista curta de testes manuais para o Thiago.
- Testar no Win 10 e no 11.
- Licenças: pode estudar projetos abertos (Seelen UI, komorebi, ManagedShell/Cairo, PresentMon) para entender abordagens; **não copiar código** sem licença compatível e atribuição; não copiar ícones, imagens, nomes ou textos de concorrentes nem da Apple.
- Se algo não couber nas metas ou for impossível no Windows: mostrar números e propor alternativas. **Nunca cortar uma função em silêncio.**

## Comandos
- Build release: `cargo build --release`
- Rodar o laboratório do vidro: `cargo run --release -p glass-lab`
- Medir: `powershell -ExecutionPolicy Bypass -File scripts\medir.ps1 -Processo glass-lab -Minutos 10`
