# Guia completo do Vitral

[English](GUIDE.md) · **Português** · [Voltar ao início](../README.pt-BR.md)

Tudo o que cada parte faz, os atalhos e as opções. Medições em [BENCHMARKS.md](../BENCHMARKS.md), plano em
[PLANO.md](PLANO.md) e regras do projeto em [CLAUDE.md](../CLAUDE.md).

**Nesta página:** [Instalar](#instalar) · [Ilha](#ilha-dinâmica-vitralexe) · [Dock](#dock) · [Barra superior](#barra-superior) ·
[Configurações](#configurações-do-vitral) · [Jogos e navegador](#jogos-e-navegador-rápido) · [Novidades](#novidades-recentes) ·
[Pacote](#pacote-e-instalação) · [Compilar](#compilar) · [Medir](#medir)

## Instalar

Baixe `Instalar Vitral.exe` (na [página de versões](https://github.com/Wawrzenieck/Vitral/releases)) e abra. Ele instala só para você, sem
administrador, em `%LOCALAPPDATA%\Programs\Vitral`, com atalho no menu Iniciar e a opção de abrir com o Windows.
Para guardar em outra pasta, clique em **Configuração avançada**. Se o Vitral já estiver instalado, ele se muda para a pasta nova.
Para desinstalar: Configurações do Windows › Aplicativos › Vitral › Desinstalar.

Para montar o instalador:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\montar-instalador.ps1
```

Sai em `dist\Instalar Vitral.exe`. Opções: `--desinstalar`, `--silencioso`, `--destino <pasta>`,
`--foto <pasta>` (desenha as telas em PNG) e `--idioma <código>`.

## Ilha dinâmica (`vitral.exe`)

Fica no topo do monitor principal, sobre o Vidro Líquido.

Abrir:

```powershell
.\target\release\vitral.exe
```

O que ela faz:
- **Música** de qualquer player que fale com o Windows (Spotify, YouTube no navegador, Media Player…): capa, nome, progresso, botões anterior/tocar/próxima. Pausas curtas não fecham a ilha. O vidro ganha um toque da cor da capa.
  - Clique na **barra de progresso** para pular para aquele ponto da música.
  - Clique na **capa ou no nome** para trazer o player para a frente.
  - **Rodinha do mouse** sobre a ilha muda o volume (2% por clique da rodinha).
  - **Barrinhas que dançam com o som**: desligadas por padrão (gastam ~0,5% de CPU enquanto a música toca); ligue no menu.
- **Abre com o Windows** (ligado por padrão). Para desligar: botão direito na ilha → "Abrir com o Windows". Se você desativar o Vitral na aba "Inicializar" do Gerenciador de Tarefas, a ilha respeita.
- **Letras sincronizadas** (LRCLIB): a linha cantada aparece na ilha; aberta, mostra também a próxima linha, apagada. Vêm ligadas e usam a internet; desligue no menu do botão direito. Clique numa linha da letra para a música ir até ela. As letras ficam guardadas em `%APPDATA%\Vitral\cache\letras`.
- **Capa pela internet** (desligada por padrão): alguns players não mandam a capa do álbum, ou mandam só o ícone deles. Ligada em Configurações → Ilha dinâmica, a opção busca a capa no MusicBrainz e no Cover Art Archive (gratuitos, sem conta). Só nesses casos ela envia o nome da música e do artista. As capas ficam em `%APPDATA%\Vitral\cache\capas`.
- **Avisos** de volume, brilho (tela do notebook), saída de som/fone (com bateria, se o Bluetooth informar), carregador ligado/desligado e bateria fraca (20% e 10%).
- **Temporizador**: abra a ilha sem música e escolha 5, 15, 25 ou 45 min. A contagem aparece na pílula (ou como ícone, se houver música); no fim, aviso e um bip.
- **Câmera e microfone em uso**: bolinhas na pílula enquanto algum app usa.
- **Agentes de IA** (Claude Code etc.): veja [AGENTES.md](AGENTES.md). Com a ilha aberta, aparece quem está trabalhando e há quanto tempo.
  Clique no indicador do agente, nas linhas de agentes da ilha aberta ou em **Configurações → Vibe Coding → Sessões de agentes** para ver os projetos, estados e tempos. Use as setas ou a rodinha se houver mais de quatro sessões.
- **Permitir ou negar o Claude Code pela ilha** (desligado por padrão; Configurações → Inteligência artificial): o pedido aparece na ilha com os botões. Comandos longos demais para aparecer inteiros só podem ser respondidos no terminal. Para mudanças em arquivos, a ilha mostra o caminho e quantas linhas entram e saem, não o conteúdo.
- **Entrar nas reuniões**: quando um compromisso da agenda com chamada de vídeo (Meet, Teams, Zoom, Webex e outros) está para começar, a ilha oferece **Entrar**. O mesmo botão fica no calendário. Desliga em Configurações → Aplicativos.
- Mouse parado sobre a ilha (ou clique) abre: relógio, data e temporizador, ou o player completo. Ao tirar o mouse, ela espera um instante antes de fechar.
- **Encolher com música** (Configurações → Ilha dinâmica, ou botão direito na ilha): depois de 3, 5, 10 ou 30 segundos, ela vira uma linha fina e deixa de cobrir as abas do navegador. Volta quando a música muda ou o mouse para no topo. Vem desligado.
- Some sozinha em tela cheia e jogos.

Atalhos: `Ctrl+Alt+Shift+I` esconde/mostra, `Ctrl+Alt+Shift+Q` fecha.
Botão direito: qualidade do vidro, **formato** (notch colada no topo, o padrão, ou ilha flutuante), **tamanho** (pequena/normal/grande), **abrir a ilha** (ao parar o mouse ou só ao clicar), **monitor** (com mais de um), ilha discreta (linha fina quando parada), barrinhas que dançam, letras, abrir com o Windows, **dock** e **barra superior** (liga/desliga), aparecer nos prints, esconder, sair.
As escolhas ficam salvas em `%APPDATA%\Vitral\config.ini` (com cópia `config.ini.bak`).

Demonstração para fotos: `vitral.exe --prints --demo aberta|musica|musica-aberta|volume|brilho|fone|agente|temporizador|temporizador-aberta|temporizador-curto|bateria|bateria-fraca|fim-temporizador|notch`.

## Dock

Barra de apps de vidro embaixo da tela, junto com a ilha (mesmo programa, `vitral.exe`). Ligado por padrão.

- Começa com os apps **fixados na barra do Windows**; depois de uma linha fina, os apps abertos que não estão fixados.
- **Ampliação em onda** ao passar o mouse, com o nome do app em cima. Bolinha embaixo = app aberto (mais larga no app em uso, laranja quando ele pede atenção).
- **Clique**: abre o app; se já está aberto, traz para a frente; clicando de novo, minimiza. Com várias janelas, cada clique vai para a próxima. Botão do meio: nova janela.
- **Miniaturas**: parando o mouse num app aberto, aparecem as janelas dele ao vivo (desenhadas pelo próprio Windows, quase sem gastar memória). Clique numa miniatura para ir até a janela; o **×** (ou o botão do meio) fecha a janela.
- **Arrastar** um fixado troca de lugar; arrastar para cima e soltar tira do dock. Segurar um ícone em cima de outro junta os dois num grupo.
- **Número de avisos** no ícone: quantas notificações o app mandou desde a última vez que você o abriu (Configurações → Dock para desligar).
- **Música na prévia**: a miniatura da janela do player tem os botões anterior, tocar/pausar e próxima.
- **Botão direito num app**: lista de janelas, nova janela, fixar/tirar do dock, fechar.
- **Botão direito no dock**: ocultar o dock (nunca / quando uma janela encostar / sempre), tamanho dos ícones, ampliar ao passar o mouse, **esconder a barra de tarefas do Windows**, desligar o dock.
- Em tela cheia sem bordas, o dock pode virar um mini dock no topo. A última linha da tela, inclusive em outros monitores, é a área de ativação do dock oculto.
- Desligou o dock e quer de volta? Botão direito na **ilha** → "Dock". Sem dock, a barra do Windows nunca fica escondida.

### Esconder a barra de tarefas do Windows

Com o dock ligado, a barra do Windows fica escondida e o dock ocupa o rodapé da tela. Para trazê-la de volta:
botão direito no dock → "Esconder a barra de tarefas do Windows".
Segurança (sem mexer nos arquivos do Windows, sem injetar nada no Explorer):
- O **vigia** (`vitral-guard.exe`, ~1 MB) devolve a barra se o Vitral fechar, travar ou der erro.
- **Atalho de emergência: `Ctrl+Alt+Shift+F12`** devolve a barra na hora, mesmo com o Vitral travado.
- Ao sair do Vitral (ou desligar o PC) a barra volta exatamente como estava (inclusive o "ocultar automaticamente").
- Se o Explorer reiniciar, nada duplica; a barra volta a ficar escondida.
- **Modo de segurança**: se o Vitral cair 2 vezes seguidas logo ao abrir, ele abre sem esconder a barra e com vidro simples.

Demonstração: `vitral.exe --prints --demo dock|dock-lupa`.

## Barra superior

Ícones em grupos de vidro nas laterais do monitor da ilha, com a ilha independente no centro. Em telas estreitas, **Mais** abre os controles e ícones que ficaram sem espaço. O botão **IAs** abre os limites e horários de renovação. A barra é ligada por padrão, e as janelas maximizadas param embaixo dela.

- **Esquerda**: a **casinha** (vai direto para a área de trabalho; clique de novo para voltar às janelas), a **lupa** (clique: menu Iniciar do Vitral, com busca, apps mais usados e botões de energia; botão direito: menu do sistema), nome do app em uso, as **áreas de trabalho** (quando há mais de uma; clique para trocar) e, numa cápsula própria, as **informações**: uso das IAs (com o ícone de cada uma, numa ficha só por IA com a sessão de 5 h e a semana lado a lado, ex.: `5h 0% | sem 16%`; no painel, um bloco por IA com os dois limites juntos; **Conectar o Claude** abre o Claude Code para renovar o login; o **Gemini/Antigravity** aparece depois de instalar o Antigravity CLI do Google e ligar a consulta no botão direito da barra; o **ChatGPT** mostra o saldo geral, que desde dez/2026 é o mesmo do chat e do Codex: ao vivo com o Codex CLI instalado e a consulta ligada, senão pelo que o Codex gravou da última vez), foco (Pomodoro), clima e, se ligado, CPU e memória. Para devolver as informações à direita: botão direito na barra → "Informações do lado esquerdo".
- **Direita**: o sistema: ícones da **bandeja** (os mesmos da área de notificação do Windows: clique, clique direito e dica ao parar o mouse), rede, som, bateria, data e hora. Opcional: uso de CPU e memória (botão direito na barra).
- **Botão de energia** (à esquerda): desligar, reiniciar, suspender, bloquear e sair da conta. A **engrenagem** abre as Configurações do Vitral (outro clique fecha). A **chave inglesa** abre o Painel de Controle do Windows e vem escondida: para mostrar, botão direito na barra → "Itens da barra". A **Lixeira** abre num clique e minimiza no seguinte.
- **Central de controle** (as duas chavinhas, à direita): rede, som, brilho e microfone num painel só. Um clique liga ou desliga; **segurar** o botão (ou clicar no nome embaixo dele) abre a lista de redes, de aparelhos ou o painel de som ali mesmo.
- **Do seu jeito**: arraste um ícone pela barra para mudar a ordem. Botão direito nele → "Esconder" (em todos os ícones, inclusive a Lixeira e o botão de energia), ou "Itens da barra" para escolher o que aparece (as mesmas chaves estão nas Configurações, página Barra superior).
- **Espaço na tela** (nas boas-vindas, nas Configurações ou com o botão direito na barra): reservar um espaço só dela (padrão), ficar por cima das janelas ou sumir sozinha até o mouse encostar no topo.
- **Aparecer nos prints**: de fábrica, o Vitral não sai em prints e gravações, para o vidro não capturar a si mesmo. A opção (boas-vindas, Configurações ou tecla P na ilha) vale para a barra, o dock, a ilha e os painéis; enquanto estiver ligada, o vidro fica fixo.
- **Clique na rede**: só conexões: Wi-Fi e Bluetooth (liga/desliga), Projetar (Win+K), modo avião, ponto de acesso, VPN e atalhos. **Redes Wi-Fi** mostra as redes por perto e conecta ali mesmo, com a senha. **Aparelhos Bluetooth** mostra os aparelhos Bluetooth pareados; fones e caixas de som têm o botão de conectar. Redes de empresa e parear um aparelho novo continuam no Windows. Nas versões recentes do Windows 11, a lista de redes precisa da Localização ligada; o painel avisa e leva até lá.
- **Clique no som**: só som: volume, mudo, volume e mudo do microfone, saída de áudio e volume por app.
- **Clique na bateria**: bateria, brilho (tela do notebook ou monitor externo com DDC/CI) e energia.
- **Servidores locais** (localhost, para quem programa): desligado por padrão; ligue no botão direito da barra → "Mostrar servidores locais (localhost)".
- **Clique no relógio**: calendário do mês (setas ou rodinha trocam o mês).
- **Rodinha sobre o som**: muda o volume.
- Some em tela cheia e jogos. Desligar: botão direito na barra → "Desligar a barra superior" (ou na ilha → "Barra superior").

### Como os ícones da bandeja chegam aqui (sem injetar nada no Explorer)

Os programas mandam seus ícones para a primeira janela "Shell_TrayWnd" que encontram. O Vitral cria uma janela
invisível com esse nome, guarda uma cópia de cada ícone e **repassa tudo ao Explorer**, que continua funcionando
igual. Se o Vitral fechar ou travar, os programas voltam a falar só com o Explorer, que já tem todos os ícones.
(É a mesma ideia usada por barras alternativas de código aberto; o código do Vitral foi escrito do zero.)

Demonstração: `vitral.exe --prints --demo barra|barra-controles|barra-calendario`.

## Configurações do Vitral

Abra com **Ctrl+Alt+Shift+S** ou com o botão direito na ilha ou na barra superior → **Configurações do Vitral**. As páginas são **Aparência**, **Ilha**, **Dock**, **Barra superior**, **Atalhos**, **Vibe Coding**, **Celular**, **Área de trabalho**, **Vidro** e **Geral**.

- Em **Aparência**, alterne o contraste e a redução de movimento. A prévia acompanha a aparência escolhida. Em **Ilha**, teste o tamanho e o formato na mesma prévia.
- Em **Dock**, ajuste ampliação e tamanho, experimente os modos de ocultação, ou ligue o mini dock no topo. O atalho de emergência da barra do Windows continua em **Ctrl+Alt+Shift+F12**.
- Em **Vibe Coding**, abra o painel de sessões, ajuste o comportamento de suspensão durante tarefas e ligue o painel de uso das IAs.

Demonstrações sem dados reais: `vitral.exe --prints --demo configuracoes` e `vitral.exe --prints --demo agentes`.

## Jogos e navegador rápido

- **Em jogos o Vitral sai da frente**: no monitor do jogo, a ilha, a barra e o dock somem por completo, e nada nosso aparece ou se mexe por cima. O Alt+Tab volta a ser o do Windows. A maioria dos jogos é reconhecida sozinha; se algum escapar, coloque em Configurações → Aplicativos → **Meus jogos**.
- **Ctrl+Alt+Shift+F** liga ou desliga a faixa de FPS, CPU e GPU. Ela aparece no canto superior direito do monitor da janela em tela cheia sem bordas e deixa os cliques passarem. Também dá para ligar pelo menu **Jogos e sistema** da barra superior.
- **Ctrl+Alt+Shift+B** abre ou fecha o navegador rápido. Digite o endereço e pressione **Enter**. Use **Ctrl+L** na página para voltar à barra de endereço ou **Esc** para fechar. O WebView2 é carregado ao abrir a janela e encerrado ao fechar. O perfil de navegação fica em `%APPDATA%\Vitral\navegador`.
- Se o Windows restringir o acesso ao contador de FPS, a faixa informa **FPS sem permissão** e ainda mostra CPU e GPU quando os contadores estão disponíveis. Quando o jogo não envia quadros pelo DirectX monitorado, o FPS aparece como **—**. Jogos em tela cheia exclusiva podem ocultar as duas janelas. Para sobrepor, use o modo janela sem bordas do jogo.

## Novidades recentes

- **Visualizador de fotos**: digite "fotos" na busca, use **Ver e editar no Vitral** no botão direito do explorador, ou torne-o o padrão do Windows em Configurações → Ferramentas → **Abrir as fotos com o Vitral** (o Windows pede que você mesmo escolha na tela que abre).
  - **Ver:** zoom no ponto do mouse, setas para passar, miniaturas, tela cheia (`F11`), apresentação (`F5`), dados da foto (`I`) e comparar duas fotos. `F1` mostra todos os atalhos.
  - **Editar** (`E`): cortar, endireitar, girar, espelhar, luz e cor, estilos prontos, desenhar, escrever, pixelar e mudar o tamanho. Tudo tem desfazer.
  - **Salvar:** por padrão grava uma cópia ao lado. **Salvar na foto** manda a original para a lixeira. Girar um JPG não perde qualidade.
  - **Abre sozinho:** JPG, PNG, BMP, TIFF, ICO, GIF animado, WebP, SVG, PSD (a imagem final, sem camadas), TGA e QOI. **RAW, HEIC, AVIF e JPEG XL** dependem de extensões da Microsoft; se faltar uma, o visualizador diz qual.
  - **Limites:** textos dentro de um SVG não aparecem; editar um GIF ou WebP animado salva só o quadro parado; EXR e HDR não abrem.
- **Explorador de arquivos** (`Ctrl+Alt+E`): dois lados na mesma janela (`Ctrl+D`; `Tab` troca de lado), prévia ao lado da lista (`Alt+P`), Downloads agrupada por data, e ZIP, 7z, RAR e TAR abertos como pastas (`Ctrl+E` extrai). De dentro de um compactado dá para copiar, mas ainda não arrastar para fora; arquivos com senha não abrem.
- **Widgets em qualquer lugar**: Configurações → Widgets → **Arrumar os widgets**. Arraste cada um, com encaixe nas bordas e nos vizinhos, e escolha tamanho e estilo. Quem não mexer continua com a coluna do canto.
- **Clique no canto mostra a área de trabalho**: Configurações → Área de trabalho; escolha o canto. Vale para as janelas daquele monitor, e outro clique as traz de volta. Desligado por padrão.

- **Dock em qualquer borda** (embaixo, em cima, à esquerda, à direita) e **estilo barra** ocupando a borda toda:
  botão direito no dock → "Posição na tela".
- **Arrastar para o dock**: solte atalhos, programas, pastas ou arquivos do Explorador ou da área de trabalho
  num espaço do dock para fixar. Soltos em cima de um app, abrem com ele; em cima de uma pasta fixada, são
  copiados para ela (com "Desfazer" do Windows).
- **Grupos de apps**: botão direito no dock → "Novo grupo de apps". Solte atalhos ou programas em cima do grupo
  para adicioná-los (ou botão direito num app → "Adicionar a um grupo"); o clique mostra a lista dos apps do grupo.
- **Dock em outro monitor**: botão direito no dock → "Posição na tela" → Monitor 1, 2, 3…
- **Aviso de versão nova**: uma vez por dia o Vitral pergunta ao GitHub se saiu uma versão mais nova. Se saiu, a ilha avisa uma vez,
  a engrenagem da barra ganha um pontinho azul e o botão direito na barra mostra "Baixar a versão…". Não envia nada sobre você e não
  instala nada sozinho. Vem ligado; desligue nas Configurações → "Avisar quando sair versão nova".
- **Microfone em uso**: quando um app abre o microfone, a ilha mostra o nome e o ícone dele (Configurações → Ilha).
- **Notificações com o ícone do app**, quem mandou e o texto.
- **Pilhas de pastas**: "Fixar uma pasta (pilha de arquivos)…" mostra os arquivos mais recentes num menu.
- **Perfis do dock** (3 conjuntos de apps fixados) e **perfis do navegador** (Chrome, Edge, Brave, Vivaldi, Firefox):
  abrir ou fixar um perfil específico.
- **Trocar o ícone** de um app e **pacotes de ícones** (pasta `%APPDATA%\Vitral\pacotes-de-icones`, com LEIA-ME).
- **Executar como administrador** e **Abrir o local do arquivo** no menu de cada app (o pedido de admin é do Windows).
- **Ilha em 5 posições**: no meio do topo, nos cantos (abaixo da barra) ou nas laterais da tela.
- **Temas instaláveis**: arquivos `.ini` em `%APPDATA%\Vitral\temas` (cor, opacidade, cantos, refração, brilho,
  granulado, saturação e destaque). Menu da ilha → Tema → "Abrir a pasta dos temas…" cria um exemplo comentado.
- **Vidro ao vivo por parte** (dock, barra, ilha, painéis, widgets): Configurações → Vidro.
- **Idioma do teclado** na barra (só com 2 ou mais layouts): o clique abre a lista dos idiomas instalados para escolher, e "Adicionar ou remover idiomas…".
- **Calendário do Windows** somado aos links ICS (só no Vitral instalado pelo pacote MSIX).
- **Menu próprio de vidro** no clique direito e **menu do sistema** no botão direito da lupa.
- **Notificações só na ilha** (ligado por padrão): os balões e o aviso de volume do Windows saem da tela e a ilha mostra o aviso;
  tudo continua na central de notificações. Desligar: Configurações → Ilha → "Só na ilha".

- **Página Conheça** (Configurações): botões "Mostrar" que demonstram cada recurso na hora.
- **Janelas entram no dock** (efeito gênio) ao minimizar pelo dock, e saem dele ao voltar. Clicar no meio do caminho inverte.
  O botão de minimizar da própria janela continua com a animação do Windows. Desliga em Configurações → Dock.
- **Um dock em cada monitor**: Configurações → Dock. O botão direito em cada dock muda só aquele monitor.
- **Ampliar no lugar**: o ícone cresce sem empurrar os vizinhos (Configurações → Dock → Jeito de ampliar).
- **Visão das janelas** (`Ctrl+Alt+J`, ou `janelas` na busca): todas as janelas e áreas de trabalho de uma vez.
- **Avisos em cima do dock** quando a ilha está escondida (`Ctrl+Alt+Shift+I`).
- **Motor do vidro**: "Com refração" (padrão) ou "Leve", em que o Windows desfoca o fundo e o Vitral não lê a tela.
- **Neve ou chuva no dock**, desligada por padrão; pode seguir o clima da cidade.
- **Comprimir imagem até um tamanho** (200 KB, 500 KB, 1 MB, 2 MB): roda de conversão → Reduzir.

## Pacote e instalação

- Ícone próprio: `packaging\icone\gerar_icone.py` (gera o `.ico` e as imagens do pacote).
- MSIX: `powershell -ExecutionPolicy Bypass -File packaging\msix\montar.ps1` gera `target\msix\Vitral.msix`.
  Para testar instalado neste PC (Modo de desenvolvedor): `packaging\msix\instalar-teste.ps1`.
- winget: manifestos em `packaging\winget\manifesto` e passo a passo em `packaging\winget\LEIA-ME.md`.

## Compilar

Precisa do Rust (`rustup`, versão estável) e do Visual Studio Build Tools com C++ e Windows SDK.

```powershell
cargo build --release
```

## Laboratório do vidro (Fase 0)

```powershell
.\target\release\glass-lab.exe --hud
```

Abre um dock de teste no meio da parte de baixo do monitor principal.

| Atalho (Ctrl+Alt+Shift + …) | O que faz |
|---|---|
| 1 / 2 / 3 / 4 | Qualidade Baixo / Médio / Alto / Economia |
| B | Troca a captura (Desktop Duplication ↔ Graphics.Capture) |
| H | Painel de medições |
| P | Aparecer nos prints (vidro estático) |
| L | Troca as luzes |
| M | Próximo monitor |
| Q | Sair |

Ctrl + arrastar com o botão esquerdo move o dock.

Opções: `--quality baixo|medio|alto|economia`, `--backend dda|wgc`, `--monitor N`,
`--hud`, `--animate`, `--plain`, `--quit-after SEGUNDOS`, `--selftest`.

Logs em `%APPDATA%\Vitral\logs\`.

## Medir

```powershell
powershell -ExecutionPolicy Bypass -File scripts\medir.ps1 -Processo glass-lab -Minutos 10
```

Os resultados ficam em `medicoes\` (CSV + `resumos.jsonl`).

Comparar com os concorrentes (soma todos os processos, inclusive WebView2): veja [COMPARAR.md](COMPARAR.md).
