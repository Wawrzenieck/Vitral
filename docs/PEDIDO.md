# Projeto: [NOME DO APP] — dock, barra superior e ilha dinâmica para Windows 10 e 11

Você é o engenheiro principal deste projeto. Eu (Thiago) não escrevo código à mão: você escreve, compila, testa e me explica em português simples o que fez e quais comandos eu preciso rodar. Antes de escrever código, leia este documento inteiro, entre em modo de planejamento e me apresente a arquitetura e o plano de fases para aprovação.

## 1. Objetivo

Criar um app para Windows 10 e 11 que una, num só programa, tudo o que fazem estes três concorrentes, e que seja melhor que cada um deles:

- **Dock Productivity** (Microsoft Store, ID 9NKN5P7B4V4Z): dock com vidro, barra de menus estilo macOS, ilha dinâmica e widgets de produtividade.
- **NotchPixel** (Microsoft Store, ID 9MXCRL0XBGPH): notch/ilha com música e letras, área de transferência, arquivos para o celular, controle remoto pelo celular, faixa de FPS em jogos, barra de tarefas e Iniciar próprios.
- **Seelen UI** (código aberto): dock em qualquer borda, barra de status, menu Iniciar com busca, Alt+Tab, organização de janelas lado a lado (tiling) e áreas de trabalho virtuais.

"Melhor" significa, de forma mensurável: menos RAM e CPU, mais estável, visual mais bonito e fluido, e todas as funções num só app.

## 2. Prioridades (em ordem — em caso de conflito, a de cima vence)

1. **Consumo mínimo de RAM**, mesmo com todas as funções ligadas.
2. **Estabilidade:** nunca deixar o usuário sem barra de tarefas, nunca travar o Windows Explorer.
3. **Visual:** glassmorphism e vidro líquido bonitos e fluidos, na taxa de atualização do monitor.
4. **Funcionalidades:** todas as dos três concorrentes, mais os diferenciais da seção 7.

## 3. Metas mensuráveis (orçamento de recursos)

Meça sempre a **memória privada (Private Working Set)** do build release, no Windows 10 e no Windows 11.

| Cenário | Meta de RAM | CPU parado |
|---|---|---|
| Núcleo (dock + barra superior + ilha), parado | ≤ 40 MB | < 0,5% |
| Todos os módulos ligados (exceto papel de parede em vídeo e navegador embutido) | ≤ 80 MB | < 1% |
| Papel de parede em vídeo ligado | + até 40 MB (com decodificação por hardware) | pausa quando a área de trabalho está coberta |
| Módulo desligado | 0 MB (não carregado ou liberado) | 0% |

Outras metas: abrir em menos de 1 segundo; animações sincronizadas com a taxa de atualização do monitor; nenhuma alocação contínua em repouso (memória estável depois de 1 hora ligado).

Essas metas são o ponto de partida. Se medir e uma for impossível, me mostre os números e proponha alternativas. Nunca aceite uma piora de consumo sem me avisar. Antes do lançamento, instale os três concorrentes na mesma máquina, meça o consumo deles nos mesmos cenários e registre tudo em `BENCHMARKS.md`. O nosso precisa ganhar.

## 4. Stack obrigatória (escolhida para gastar pouca RAM)

- **Linguagem:** Rust (estável), com o crate `windows` (windows-rs) para as APIs do Windows.
- **Renderização nativa:** Direct3D 11 + Direct2D + DirectComposition + DirectWrite + WIC. Shaders HLSL próprios para os efeitos.
- **Proibido no núcleo:** WebView/WebView2, Electron, Tauri, .NET/WPF/WinUI, Qt, Flutter ou qualquer runtime pesado. A única exceção é o "navegador rápido" (seção 6.9), que só carrega o WebView2 sob demanda e o libera ao fechar.
- **Arquitetura:** um único processo; uma thread de interface e renderização, mais threads de trabalho. Cada módulo é carregado só quando ligado e liberado por completo quando desligado (use Cargo features e inicialização preguiçosa).
- **A tela de configurações também é nativa**, desenhada com o mesmo renderizador.
- **Configuração:** arquivo em `%APPDATA%\[NOME DO APP]\`, com exportar e importar backup.
- **Idiomas:** pt-BR padrão, mais en, es e zh-CN no lançamento. Estrutura pronta para adicionar outros.
- **Distribuição:** pacote MSIX para a Microsoft Store (a identidade do pacote é necessária para ler notificações e o calendário), mais um manifesto para o winget.
- **Sistema mínimo:** Windows 10 versão 2004 (build 19041), x64. Detecte os recursos em tempo de execução e use alternativas no Windows 10 quando algo for exclusivo do Windows 11. Deixe ARM64 preparado para depois.
- **Sem privilégio de administrador** para o uso normal. **Sem injeção de DLL no Explorer**: é instável e antivírus costumam bloquear.

## 5. Efeitos visuais

### 5.1 Glassmorphism
- Desfoque, tinta translúcida, granulado sutil e borda fina de luz.
- No Windows 11, use os fundos do próprio sistema (Acrylic/Mica, via `DwmSetWindowAttribute`) quando servirem. No Windows 10, use o nosso desfoque como alternativa.

### 5.2 Vidro líquido (inspirado no Liquid Glass da Apple)
Na interface e no marketing, chame o efeito por um nome nosso, como "Vidro Líquido", e não pelo nome da Apple.

- **Captura do que está atrás:** use Windows.Graphics.Capture no Windows 11, com a borda amarela desligada. No Windows 10, use DXGI Desktop Duplication para evitar a borda amarela. Excluir as nossas janelas da captura com `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)`. Confirme em teste que isso funciona nas duas versões.
- **Shader próprio:** desfoque gaussiano; refração nas bordas por deslocamento, calculada a partir do formato arredondado do elemento; brilho especular na borda; aberração cromática sutil; reflexo que acompanha o cursor.
- **Duas fontes de luz configuráveis** (direção, intensidade e brilho), como no Dock Productivity.
- **Ligar ou desligar separadamente** no dock, na barra superior, na ilha, nos painéis e nos widgets.
- **Desempenho:** capture só a região atrás do elemento; reduza a resolução para 1/2 ou 1/4 antes de desfocar; atualize só quando o conteúdo de trás mudar, em taxa reduzida quando parado; pause em tela cheia, em jogo e na economia de bateria.
- **Níveis de qualidade:** Baixo, Médio, Alto e "Economia", que troca para um vidro estático sem captura.
- **Efeito colateral a resolver:** janelas excluídas da captura somem de prints e gravações de tela. Crie uma opção e um atalho para mostrá-las nos prints, trocando temporariamente para o vidro estático.

### 5.3 Animações e temas
- Animações com física de mola, sincronizadas com o compositor. A ampliação dos ícones em onda tem que ser suave.
- Temas: Preto, Vidro, Vidro Líquido, Acrílico e Suave. Claro, escuro ou automático. Cor de destaque tirada do papel de parede.
- Pacotes de ícones e temas instaláveis pelo usuário.

## 6. Funcionalidades (a soma dos três concorrentes)

A origem de cada função está entre colchetes: [DP] Dock Productivity, [NP] NotchPixel, [SU] Seelen UI.

### 6.1 Dock e barra de tarefas
- Substitui a barra de tarefas do Windows e a esconde com segurança [DP][NP][SU].
- Estilo dock centralizado ou barra de largura total; em qualquer borda, configurável por monitor [SU].
- Ícones grandes com ampliação em onda [DP].
- Arrastar apps, atalhos e pastas da área de trabalho ou do Explorador; eles ficam onde foram soltos [DP][NP].
- Trocar o ícone de qualquer app [DP]; pastas estilo macOS [DP]; grupos de apps e perfis de dock [SU].
- Indicador de app aberto, prévia das janelas ao passar o mouse, ocultar automaticamente [SU].
- Botão direito: rodar como administrador, fechar, fixar [NP].
- Perfis de navegador separados [NP]; badges de contagem, como as do WhatsApp [NP].
- Ícones da bandeja do sistema (Wi-Fi, Discord, antivírus etc.). Esta é a parte mais difícil: estude como o ManagedShell (do Cairo Desktop) recebe os ícones de bandeja e proponha a abordagem antes de implementar.

### 6.2 Barra superior (menu bar)
- Barra estilo macOS com relógio, calendário, clima e música [DP][SU].
- Estatísticas ao vivo de CPU, RAM, rede e bateria [SU].
- Painéis do sistema: Wi-Fi, Bluetooth, volume, brilho, energia [SU].
- Indicadores das áreas de trabalho virtuais [SU].

### 6.3 Ilha dinâmica / notch
- Formato notch ou ilha flutuante, de qualquer tamanho, no topo ou na lateral [NP].
- Mostra a música, timers, notificações e alertas de forma contextual. Abre ao passar o mouse ou ao clicar, conforme a configuração.
- Pop-ups de volume e brilho; bateria dos fones Bluetooth; indicadores de câmera e microfone em uso.
- Status de agentes de IA, como o Claude Code trabalhando ou terminado [NP].

### 6.4 Música
- Controles de qualquer player via `GlobalSystemMediaTransportControlsSessionManager` (Spotify, navegador, players locais) [DP][NP].
- Capa do álbum, barra de progresso e cores tiradas da capa.
- Letras sincronizadas pela API gratuita do LRCLIB, com cache local [NP].

### 6.5 Produtividade
- Timer Pomodoro configurável [DP]; quadro de tarefas [DP]; lembretes [NP]; notas rápidas.
- Compromissos do calendário do Windows [DP]; opção de importar uma agenda por link ICS (Google Calendar).
- Clima pela API gratuita do Open-Meteo, sem chave [DP].

### 6.6 Área de transferência e arquivos
- Histórico da área de transferência, com itens fixados que continuam depois de reiniciar o PC [NP].
- Prateleira de arquivos: arrastar arquivos para guardar temporariamente e soltar em outro lugar [NP].

### 6.7 Lançador e menu Iniciar
- Menu Iniciar próprio [NP][SU] e lançador com busca de apps, arquivos e web, mais cálculos [DP][SU].
- Abrir apps favoritos com um clique [DP].

### 6.8 Janelas e organização
- Alt+Tab próprio com miniaturas ao vivo das janelas [NP][SU].
- Organização automática de janelas lado a lado (tiling), com navegação pelo teclado [SU].
- Áreas de trabalho virtuais com nomes, layouts salvos e regras por app [SU].

### 6.9 Sistema e jogos
- Modo jogo: esconde e pausa tudo em tela cheia para liberar desempenho [DP].
- Faixa de FPS, CPU e GPU sobre os jogos [NP]. Estude o PresentMon (Intel, código aberto) para medir FPS via ETW.
- Tecla única para silenciar o microfone [NP].
- Navegador rápido que abre sobre jogos em tela cheia [NP]: carrega o WebView2 só ao abrir e libera tudo ao fechar.

### 6.10 Celular
- Enviar arquivos do PC para o celular e do celular para o PC [NP].
- Controle remoto do PC pelo celular (mídia, volume, atalhos, abrir apps) [NP].
- **Diferencial:** sem instalar app no celular. O PC serve uma página web leve (PWA) na rede local, e o pareamento é por QR Code com token. Desligado por padrão, só na rede local e com conexão protegida.

### 6.11 Área de trabalho
- Widgets na área de trabalho [NP].
- Papéis de parede animados e em vídeo, com Media Foundation e decodificação por hardware. Pausa quando a área de trabalho está coberta ou na bateria [NP][SU].

### 6.12 Notificações
- Notificações dos outros apps na ilha, via `UserNotificationListener` (precisa da identidade do pacote MSIX e da permissão do usuário) [DP].
- Avisos de atualização [DP].

### 6.13 Geral
- Vários monitores, com escala de DPI por monitor [DP][SU].
- Backup e restauração das configurações [DP].
- Sem conta, sem telemetria, sem anúncios [NP]. Acesso à internet só para clima e letras, e o usuário pode desligar.

## 7. Diferenciais para ser melhor que os três

1. **Tudo num app só, modular:** cada módulo pode ser desligado e, desligado, não gasta nada.
2. **Monitor de consumo nas configurações:** mostra a RAM e a CPU do app e de cada módulo, em tempo real. Nenhum concorrente faz isso, e é a prova da nossa prioridade.
3. **Paridade real no Windows 10**, não só no 11.
4. **Controle remoto pelo celular sem instalar app.**
5. **Português nativo** e cuidado com o usuário brasileiro.
6. **Robustez visível:** se algo der errado, a barra do Windows volta sozinha (seção 8).

## 8. Regras de robustez (obrigatórias)

- **Nunca deixar o usuário sem barra de tarefas.** Um processo vigia (watchdog) mínimo restaura a barra do Windows se o app fechar ou travar. Também restaura via hook de panic, ao sair normalmente e por um atalho de emergência.
- Tratar o reinício do Explorer (mensagem `TaskbarCreated`) e recriar tudo sem duplicar.
- DPI por monitor (Per-Monitor V2); monitores conectados e desconectados com o app aberto; mudança de resolução.
- Detectar tela cheia e jogos: esconder ou pausar efeitos automaticamente.
- Modo de segurança: se o app travar duas vezes seguidas ao abrir, abre só o núcleo com o vidro estático e avisa o usuário.
- Logs locais com rotação e tamanho máximo, para eu te mandar quando algo der errado.

## 9. Forma de trabalho

1. **Planejamento primeiro:** use o modo de planejamento. Me entregue a arquitetura (módulos, threads, fluxo de renderização, como a memória é medida) e o plano de fases. Espere a minha aprovação antes de codar.
2. **Crie um `CLAUDE.md`** no repositório com as regras deste documento, para valerem em todas as sessões.
3. **Use git** e faça um commit ao fim de cada etapa funcional.
4. **Comece pelo maior risco (Fase 0):** antes de construir as funções, prove num protótipo que o vidro líquido roda no Windows 10 e no 11 dentro do orçamento de RAM e CPU. Me mostre as medições.
5. **Ordem sugerida das fases** (ajuste se tiver motivo e me explique):
   - Fase 0: protótipo do renderizador e do vidro líquido, com medição.
   - Fase 1: dock e substituição segura da barra de tarefas, com o watchdog.
   - Fase 2: barra superior e painéis do sistema.
   - Fase 3: ilha dinâmica, música e letras.
   - Fase 4: produtividade (Pomodoro, tarefas, lembretes, clima, calendário).
   - Fase 5: área de transferência, prateleira de arquivos, lançador e Iniciar.
   - Fase 6: Alt+Tab, tiling e áreas de trabalho virtuais.
   - Fase 7: modo jogo, faixa de FPS, tecla de microfone e navegador rápido.
   - Fase 8: celular (transferência e controle remoto).
   - Fase 9: widgets e papéis de parede animados.
   - Fase 10: notificações, badges e bandeja do sistema.
   - Fase 11: configurações, monitor de consumo, idiomas, pacote MSIX e winget.
6. **Ao fim de cada fase:** compile em release, rode os testes, meça a RAM e a CPU com um script PowerShell incluído no repositório e registre em `BENCHMARKS.md`. Depois me passe uma lista curta de testes manuais para eu fazer no meu PC.
7. **Teste no Windows 10 e no 11.** Se eu só tiver um deles, me ensine a montar uma máquina virtual para o outro.
8. **Licenças e marcas:** você pode estudar projetos de código aberto (Seelen UI, komorebi, ManagedShell/Cairo Desktop, PresentMon) para entender as abordagens. Não copie código sem licença compatível e sem atribuição. Não copie ícones, imagens, nomes ou textos dos concorrentes nem da Apple.
9. **Comunicação comigo:** em português, simples e direto. Quando eu precisar fazer algo, me dê o comando exato. Se algo não couber nas metas ou for impossível no Windows, me diga e proponha alternativas. Nunca corte uma função em silêncio.
