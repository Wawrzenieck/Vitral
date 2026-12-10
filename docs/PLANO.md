# Vitral — arquitetura e plano de fases

## Contexto

Você quer um app para Windows 10 e 11 que junte dock, barra superior, ilha dinâmica e tudo o que Dock Productivity, NotchPixel e Seelen UI fazem, gastando menos RAM e CPU que cada um deles. Ainda não existe código: este plano define como o app é montado, em que ordem construímos e como medimos. Nome provisório: **Vitral** (`vitral.exe`, configurações em `%APPDATA%\Vitral\`).

**O que já vi no seu PC:** Windows 10 Pro 19045; Git, winget e Visual Studio Build Tools com C++ e Windows SDK 10.0.26100 instalados; **Rust não está instalado**. O notebook tem Intel HD 630 + NVIDIA GTX 1050, bateria e três monitores (2560×1080 principal, 1280×720, e um 1080×1920 em pé), dois deles via DisplayLink USB. Isso é ótimo para testar, mas também é o caso mais difícil para a captura de tela (ver riscos).

---

## 1. Arquitetura

### 1.1 Processos
| Processo | Função | RAM esperada |
|---|---|---|
| `vitral.exe` | O app inteiro (um único processo) | metas do documento |
| `vitral-guard.exe` | Vigia mínimo (watchdog): só Win32, sem renderizador | ~1–2 MB |

O vigia é iniciado pelo app e vigia o app (e vice-versa, se o vigia morrer o app o reinicia). Ele:
- espera o processo do app terminar (`WaitForSingleObject`) e, se terminar sem avisar, devolve a barra do Windows;
- a cada 2 s pergunta à janela do app se ela responde (`SendMessageTimeout`); travado por 5 s → devolve a barra;
- é dono do **atalho de emergência** (`Ctrl+Alt+Shift+F12`, configurável), que funciona mesmo com o app travado;
- lê de um arquivo o estado original da barra (ocultar automaticamente ligado ou não) para restaurar exatamente como estava.

### 1.2 Threads dentro do `vitral.exe`
- **Thread de interface e renderização (1):** laço de mensagens do Windows + desenho. Só desenha quando algo muda ou anima; parado, ela dorme (é assim que o CPU fica abaixo de 0,5%).
- **Threads de trabalho (2, pool pequeno):** arquivos, rede (clima, letras), chamadas WinRT assíncronas (mídia, notificações).
- **Thread de captura (1, só quando o Vidro Líquido está ligado):** recebe quadros da tela e entrega textura à renderização.
- Threads extras só existem enquanto o módulo que as usa está ligado (servidor do celular, FPS via ETW, papel de parede em vídeo).

### 1.3 Fluxo de renderização
```
DirectComposition (árvore de visuais, uma janela por superfície: dock, barra, ilha, painéis)
   └─ cada superfície = swapchain de composição (alfa pré-multiplicado)
        └─ Direct3D 11: shaders HLSL do vidro (compilados no build, embutidos no .exe)
        └─ Direct2D + DirectWrite: formas, texto, ícones (WIC para imagens)
```
- **Ritmo:** no Windows 11, espera o relógio do compositor (`DCompositionWaitForCompositorClock`); no Windows 10, swapchain com espera (`waitable swapchain`) + `DwmFlush`. Assim a animação segue a taxa do monitor (60/144 Hz) sem trabalho extra.
- **Animações:** molas físicas próprias (posição, escala, opacidade), com a ampliação em onda do dock calculada por mola.
- **Miniaturas de janelas (Alt+Tab, prévia do dock):** `DwmRegisterThumbnail` — quem desenha é o próprio Windows, custo de RAM quase zero para nós.

### 1.4 Vidro Líquido (pipeline)
1. **Captura** (atrás de um trait `CaptureBackend`, com duas implementações):
   - Windows 11: Windows.Graphics.Capture sem borda amarela.
   - Windows 10: DXGI Desktop Duplication.
   - Nossas janelas ficam fora da captura com `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)` (existe a partir do Win 10 2004).
   - No Win 11 vou medir as duas e ficar com a melhor.
2. Copia só o retângulo atrás do elemento (com margem) → reduz para 1/2 ou 1/4.
3. **Desfoque:** Kawase duplo (dá o mesmo visual do gaussiano com muito menos custo de GPU).
4. **Shader final:** o formato arredondado vira um campo de distância (SDF); a partir dele saem a refração por deslocamento na borda, o brilho especular das **duas luzes configuráveis**, a aberração cromática sutil e o reflexo que segue o cursor.
5. **Só atualiza quando o que está atrás muda** (a captura informa as regiões alteradas); parado, cai para taxa baixa; pausa em tela cheia, jogo e economia de bateria.
6. **Níveis:** Baixo / Médio / Alto / Economia. Economia = vidro estático sem captura (no Win 11 usa Acrylic/Mica do sistema; no Win 10 usa o desfoque nativo do DWM).
7. **Prints e gravações:** opção + atalho "aparecer nos prints", que troca para o vidro estático e desliga a exclusão da captura temporariamente.

### 1.5 Módulos
Cada função é um módulo com `iniciar()` e `parar()`. Desligado = nada alocado, nenhuma thread, nenhum timer. A memória é liberada de verdade (heap, texturas, objetos COM). Além disso, Cargo features permitem compilar versões sem módulos pesados (por exemplo, sem WebView2).

### 1.6 Escolhas para gastar pouca RAM
- Rede pelo **WinHTTP** do Windows (sem tokio/reqwest/rustls).
- Imagens pelo **WIC**, texto pelo **DirectWrite** (sem bibliotecas de imagem/fonte em Rust).
- Shaders compilados no build (evita carregar o `d3dcompiler_47.dll` de ~4 MB).
- Sem runtime assíncrono pesado: WinRT assíncrono + pool pequeno próprio.
- Idiomas: tabelas de textos simples embutidas (pt-BR, en, es, zh-CN), estrutura pronta para mais.
- Configuração em JSON em `%APPDATA%\Vitral\`, com exportar/importar backup.
- Tela de configurações nativa: um conjunto pequeno de componentes próprios (botão, chave, slider, lista, campo de texto) desenhado com o mesmo renderizador. **Aviso:** isso é trabalho considerável e escondido; ele cresce um pouco a cada fase em vez de ficar todo para o fim.

### 1.7 Como a memória é medida
- **Por fora (oficial, para o `BENCHMARKS.md`):** script `scripts/medir.ps1` que lê "Working Set - Private" e "% Processor Time" do processo por N minutos (padrão: 10 min parado, 1 h para o teste de vazamento), salva CSV e um resumo (média, pico, final).
- **Por dentro (monitor de consumo nas configurações):** o total do processo vem do próprio Windows. Por módulo: um alocador de memória com etiqueta por módulo (heap exato) + contabilidade própria das texturas de GPU. A parte que não dá para atribuir (driver de vídeo, DLLs do sistema) aparece como "núcleo/sistema". Vou mostrar isso honestamente, sem números inventados.

### 1.8 Estrutura do repositório
```
Cargo.toml (workspace)
crates/core       config, idiomas, logs com rotação, registro de módulos, contabilidade de memória
crates/platform   versão do Windows, DPI, energia, tela cheia, monitores
crates/render     D3D11/D2D/DComp/DirectWrite/WIC, ritmo de quadros
crates/glass      backends de captura + shaders do vidro
crates/ui         componentes, layout, molas, temas
crates/shell      esconder/restaurar barra, appbar, janelas abertas, bandeja
crates/modules/*  dock, menubar, ilha, música, produtividade, clipboard, lançador, janelas, jogo, celular, desktop, notificações
apps/vitral       executável principal
apps/vitral-guard vigia
shaders/*.hlsl    scripts/medir.ps1    packaging/ (MSIX, winget)
CLAUDE.md  BENCHMARKS.md  docs/
```

---

## 2. Regras de robustez (como cada uma será cumprida)
- **Esconder a barra com segurança:** registra o app como appbar (reserva a área da tela), salva o estado original, liga o ocultar automático e esconde `Shell_TrayWnd` / `Shell_SecondaryTrayWnd`. Nada de injetar DLL no Explorer.
- **Devolver a barra:** ao sair normalmente, no hook de panic, em falha grave (filtro de exceção) e pelo vigia.
- **Reinício do Explorer:** escuta a mensagem `TaskbarCreated` e recria tudo sem duplicar.
- **DPI por monitor V2**, monitores entrando/saindo, mudança de resolução e orientação (seu monitor em pé é um bom teste).
- **Tela cheia/jogo:** detecta pela janela em primeiro plano + `SHQueryUserNotificationState`, e pausa efeitos.
- **Modo de segurança:** contador de aberturas que falharam; duas seguidas → abre só o núcleo com vidro estático e avisa.
- **Logs:** em `%APPDATA%\Vitral\logs`, 3 arquivos de 1 MB em rodízio.

---

## 3. Riscos e coisas que o Windows não deixa fazer (avisando antes, sem cortar nada em silêncio)
1. **Captura no seu notebook:** com duas placas de vídeo, a Desktop Duplication precisa usar a placa dona de cada monitor; monitores DisplayLink podem se comportar diferente. A Fase 0 testa isso nos seus três monitores. Se falhar num monitor, aquele monitor usa o vidro estático.
2. **`WDA_EXCLUDEFROMCAPTURE` na Desktop Duplication do Win 10:** acredito que funcione, mas é exatamente o que a Fase 0 confirma. Se não funcionar, o vidro capturaria a si mesmo; plano B no Win 10: vidro estático com desfoque do DWM.
3. **Faixa de FPS:** medir FPS por ETW (como o PresentMon) exige administrador ou estar no grupo "Usuários de log de desempenho". Proposta: um passo único em que você entra nesse grupo (uma vez, com admin), sem rodar o app como admin. Sobreposição só funciona em jogos em janela sem borda/tela cheia otimizada; em tela cheia **exclusiva** não dá sem injeção (proibida). O mesmo vale para o navegador rápido sobre jogos.
4. **Calendário do Windows:** o app Email e Calendário foi aposentado pela Microsoft no fim de 2024, então a agenda do sistema pode estar vazia na maioria dos PCs. Proposta: o link ICS (Google, Outlook) vira o caminho principal, e a agenda do sistema fica como extra.
5. **Áreas de trabalho virtuais:** o Windows não tem API pública para criar/trocar áreas; só interfaces internas que mudam de versão para versão. Vou isolar isso e testar por versão do Windows; se uma atualização quebrar, a função se desliga sozinha em vez de travar.
6. **Celular sem app, conexão protegida:** página HTTPS com certificado próprio mostra aviso no celular; HTTP comum não permite instalar como PWA. Proposta: HTTP na rede local com **criptografia de ponta a ponta** usando a chave do QR Code (protege tudo mesmo sem HTTPS); a página fica salva como favorito em vez de "app instalado". Regra de firewall declarada no pacote MSIX. Decidimos isso de vez na Fase 8.
7. **Notificações e calendário precisam de identidade de pacote:** durante o desenvolvimento uso um "pacote esparso" para ter essa identidade sem empacotar tudo a cada teste.
8. **Papel de parede em vídeo atrás dos ícones:** depende de um truque do Explorer (janela WorkerW) que mudou no Windows 11 24H2. Teste por versão na Fase 9.
9. **Metas de RAM:** só o driver de vídeo já ocupa alguns MB por processo que usa Direct3D. 40 MB para o núcleo parece possível, mas o número real sai da Fase 0. Se não couber, te mostro as medições e as alternativas.
10. **Licenças:** só estudo os projetos abertos para entender abordagens. Vou conferir a licença de cada um antes (o komorebi, por exemplo, não usa licença livre comum). Nenhum código copiado.

---

## 4. Plano de fases (com dois ajustes na sua ordem)

**Ajuste 1 — bandeja do sistema mais cedo:** sem os ícones de Wi-Fi, antivírus, Discord etc., ninguém consegue esconder a barra do Windows no dia a dia. Proponho trazer a bandeja da Fase 10 para a **Fase 2** (ela mora na barra superior). Notificações e badges continuam na Fase 10.
**Ajuste 2 — base de configurações, idiomas e monitor de consumo desde o começo:** o monitor de consumo é a régua das metas, então ele nasce na Fase 0 (versão simples) e a tela completa fica na Fase 11.

**Ajuste 3 (10/12/2026, pedido do Thiago):** a ilha (Fase 3) veio logo depois da Fase 0, antes do dock e da troca da barra de tarefas, porque o Thiago está usando o PC para trabalhar e não quer a barra do Windows trocada agora. A ilha não esconde nem mexe na barra de tarefas, não reserva espaço na tela e não rouba o foco. As Fases 1 e 2 continuam na fila, na mesma ordem.

| Fase | Entrega | Como provo que funcionou |
|---|---|---|
| **Preparação** | Instalar Rust; criar a pasta do projeto, repositório git, `CLAUDE.md` com as regras do seu documento, `BENCHMARKS.md` vazio, `scripts/medir.ps1` | `cargo build` funciona |
| **0 — Protótipo do vidro (maior risco)** | Janela de teste com Vidro Líquido (as duas capturas, exclusão da captura, níveis, duas luzes, reflexo do cursor), ritmo de quadros, contabilidade de memória, logs | Medições de RAM/CPU parado e animando, nos seus 3 monitores, no Win 10 (e no 11 assim que tiver onde testar). Teste se nossas janelas somem dos prints |
| **1 — Dock + troca segura da barra** | Dock (ampliação em onda, arrastar e soltar, fixar, indicadores, prévia, ocultar automático, menu do botão direito), vigia, atalho de emergência, `TaskbarCreated`, modo de segurança | Matar o app pelo Gerenciador de Tarefas → barra volta; reiniciar o Explorer → nada duplica |
| **2 — Barra superior + bandeja** | Relógio, calendário, CPU/RAM/rede/bateria, painéis de Wi-Fi/Bluetooth/volume/brilho/energia, indicadores de áreas, **ícones da bandeja** (primeiro te apresento a abordagem estudada no ManagedShell, depois implemento) | Todos os ícones de bandeja do seu PC aparecem e respondem a clique |
| **3 — Ilha + música + letras** | Notch/ilha, pop-ups de volume/brilho, câmera/microfone em uso, bateria de fones, status de agentes de IA, controles de mídia, capa e cores, letras LRCLIB com cache | Spotify e YouTube no navegador controlados pela ilha |
| **4 — Produtividade** | Pomodoro, tarefas, lembretes, notas, clima Open-Meteo, calendário (ICS + sistema) | — |
| **5 — Clipboard, prateleira, lançador, Iniciar** | Histórico com fixados persistentes, prateleira de arquivos, busca de apps/arquivos/web/cálculos, menu Iniciar | — |
| **6 — Janelas** | Alt+Tab com miniaturas ao vivo, tiling com teclado, áreas de trabalho com nomes/layouts/regras | — |
| **7 — Jogos e sistema** | Modo jogo, faixa de FPS/CPU/GPU, tecla de microfone, navegador rápido (WebView2 só enquanto aberto) | RAM volta ao valor anterior depois de fechar o navegador |
| **8 — Celular** | Envio de arquivos nos dois sentidos, controle remoto, pareamento por QR, desligado por padrão | Teste no seu celular na mesma rede Wi-Fi |
| **9 — Área de trabalho** | Widgets, papel de parede animado e em vídeo com decodificação por hardware e pausa automática | +40 MB no máximo com vídeo |
| **10 — Notificações e badges** | Notificações na ilha, badges no dock, avisos de atualização | — |
| **11 — Acabamento e lançamento** | Tela de configurações completa, monitor de consumo por módulo, temas e pacotes de ícones, 4 idiomas, MSIX, winget, medição dos 3 concorrentes no `BENCHMARKS.md` | Vitral ganha dos três nos mesmos cenários |

**Ao fim de cada fase:** build release, testes automáticos, `medir.ps1`, registro no `BENCHMARKS.md`, commit, e uma lista curta de testes manuais para você.

---

## 5. Pendências que preciso de você
1. **Pasta do projeto:** esta sessão está numa pasta temporária. Depois da aprovação, vou te pedir para escolher uma pasta definitiva (sugestão: `C:\Users\Thiago Oliveira\code\vitral`).
2. **Windows 11:** você não respondeu. Preciso saber se tem um PC com Windows 11 ou se monto uma VM (o Hyper-V está desligado no seu PC; ligar exige admin e reinício). VM serve para testar funções, não para medir desempenho, porque não tem placa de vídeo real.
3. **Instalar o Rust** (eu te passo o comando exato: `winget install Rustlang.Rustup`, depois `rustup default stable`).

## 6. Primeiro passo depois da aprovação
Preparação + Fase 0. Ao fim da Fase 0 te mostro as medições do vidro no Win 10 e decidimos juntos se as metas se mantêm antes de começar o dock.
