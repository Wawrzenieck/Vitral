# Medições do Vitral

Medido com `scripts/medir.ps1` (RAM = "Working Set - Private", a coluna "Memória" do
Gerenciador de Tarefas; CPU = % da máquina inteira). Build release.
Os CSVs ficam em `medicoes/` (fora do git); os resumos em `medicoes/resumos.jsonl`.
Em 17/12/2026 os CSVs antigos foram apagados na limpeza do projeto: os números de cada medição
continuam aqui e em `medicoes/resumos.jsonl`; os nomes de CSV citados abaixo são só referência.

## Máquina de teste
Notebook, Windows 10 Pro 22H2 (build 19045), Intel HD 630 + NVIDIA GTX 1050, 8 núcleos lógicos,
3 monitores: 2560×1080 (principal, NVIDIA), 1920×1080 e 1080×1920 em pé (Intel; DisplayLink).

## Fase 0 — laboratório do Vidro Líquido (`glass-lab`), 10/12/2026

Dock de teste 880×230 com 9 ícones, captura Desktop Duplication, monitor principal.

| Cenário | Tempo | RAM média | RAM pico | RAM início → fim | CPU média | CPU pico |
|---|---|---|---|---|---|---|
| Alto, parado | 10 min | **9,3 MB** | 9,4 MB | 9,4 → 9,3 | < 0,01%¹ | < 0,01%¹ |
| Médio, parado | 3 min | 10,3 MB | 10,6 MB | 10,6 → 10,3 | 0,002% | 0,16% |
| Baixo, parado² | 3 min | 11,9 MB | 14,2 MB | 10,7 → 14,3 | 0,24% | 2,75% |
| Economia (sem captura), parado | 3 min | 10,4 MB | 10,8 MB | 10,8 → 10,4 | < 0,01%¹ | < 0,01%¹ |
| Alto, animando sem parar (~74 quadros/s) | 3 min | 13,5 MB | 13,9 MB | 12,0 → 13,9 | **1,76%** | 2,9% |
| Alto, animando (repetição curta) | 20 s | — | 12,9 MB | — | 1,91% | — |
| Baixo, animando (repetição curta)³ | 20 s | — | 13,1 MB | — | 1,64% | — |

¹ Abaixo da resolução do contador do Windows (o processo dorme quase o tempo todo).
² Durante essa medição havia uso real da tela atrás do dock (picos de CPU nos mesmos instantes em que a RAM subiu).
Entre os picos a RAM ficou estável. Confirmar no teste de 1 hora.
³ A medição de 3 min de "Baixo, animando" foi descartada: a tela apagou (economia de energia) e o
Windows parou de pedir quadros. Repetida por 20 s com a tela ligada.

Outros números da Fase 0:

| Item | Valor |
|---|---|
| Tempo até o primeiro quadro na tela | 0,25–0,27 s (meta: < 1 s) |
| Memória de vídeo nossa (texturas + espelho da tela) | 9,7–12,3 MB (depende do monitor) |
| Heap do Rust | 2–3 KB (quase tudo é driver de vídeo e DLLs do sistema) |
| Tamanho do `glass-lab.exe` | 315 KB |
| Threads (quase todas do driver de vídeo) | 17–22 |

### Autoteste de captura (`--selftest`) nos 3 monitores

| Monitor | Placa | Desktop Duplication | Graphics.Capture |
|---|---|---|---|
| 2560×1080 principal | NVIDIA | Some dos prints ✔ · alinhado ✔ · sem laço ✔ | Some ✔ · alinhado ✔ · atualiza ~16×/s parado ✘ |
| 1920×1080 | Intel | Some ✔ · alinhado ✔ · sem laço ✔ | Some ✔ · alinhado ✔ · atualiza ~16×/s parado ✘ |
| 1080×1920 em pé (girado 90°) | Intel | Some ✔ · alinhado ✔ · sem laço ✔ | Some ✔ · alinhado ✔ · atualiza ~15×/s parado ✘ |

No Windows 10 a Graphics.Capture não informa **onde** a tela mudou, então qualquer mudança no monitor
atualiza o vidro (e ainda mostra a borda amarela). Por isso o Windows 10 usa Desktop Duplication.
No Windows 11 testar a Graphics.Capture com regiões alteradas (`DirtyRegionMode`, 24H2+).

### Conclusões e pendências
- O vidro com captura ao vivo gasta ~9–12 MB: sobra bastante da meta de 40 MB do núcleo.
- Parado, a CPU fica abaixo de 0,01% (meta: < 0,5%).
- Animando o tempo todo custa ~1,6–1,9% de CPU (só acontece enquanto o mouse mexe no dock).
  Melhorar na Fase 1: desenhar só a área que mudou e evitar refazer o vidro inteiro a cada quadro.
- Pendente: teste de 1 hora (vazamento de memória), Windows 11, notebook só na bateria.

## Fase 3 (adiantada) — ilha dinâmica (`vitral.exe`), 10/12/2026

Build release, Windows 10 19045, monitor principal 2560×1080 (NVIDIA), qualidade Alto, ilha compacta com a
música do navegador, letras ligadas, volume/câmera/microfone/brilho acompanhados. `scripts/medir.ps1`, 10 min.

| Cenário | RAM privada (média / pico / final) | CPU média | CPU pico |
|---|---|---|---|
| Ilha parada, 10 min | 14,6 / 17,0 / 16,7 MB | 0,065% | 1,78% |

- Começa com 10,1 MB. Perto dos 4 min deu um degrau para ~16,8 MB, junto com o aumento de threads e handles
  (o player do navegador mudou de faixa/sessão e o Windows criou threads de mídia). Depois disso fica parada
  em 16,6–17,0 MB até o fim: não parece vazamento, mas **o teste de 1 hora ainda está pendente**.
- Primeiro quadro na tela em 0,26–0,37 s. Executável `vitral.exe` em release: 510 KB.
- Meta do núcleo (dock + barra + ilha) é ≤ 40 MB: a ilha sozinha usa ~17 MB.
- A única função que usa a internet é a das letras (LRCLIB); desligável no menu.

### Correção do travamento com o YouTube Music (10/12/2026)

**O que acontecia:** ao abrir uma música com vídeo, a ilha congelava para sempre (processador em 0%).
A cópia da tela (Desktop Duplication, numa thread separada) e o desenho da ilha usam o mesmo dispositivo
de vídeo e pegavam as travas internas do DXGI e do D3D em ordem trocada → as duas threads esperavam uma
pela outra. Confirmado lendo a pilha das threads do processo travado.

**Correção:**
- A captura agora pega a trava do D3D antes de chamar o DXGI (mesma ordem do desenho). Vale também para o
  `glass-lab` e para a captura do Windows 11 (WGC).
- Toda conversa com o player do Windows (dados da música, capa, comandos) tem limite de 3 s. Se a parte da
  música ficar presa mais de 8 s, ela é trocada por uma nova sozinha.
- Vigia da interface: avisa no log se ela ficar presa mais de 4 s; passou de 15 s, a ilha se reinicia
  sozinha (no máximo 3 vezes por sessão). Testado com uma trava forçada: voltou em 0,3 s.
- O YouTube Music manda o álbum um instante depois do título; isso contava como música nova (log e letra
  em dobro). Agora só título + artista contam.

| Cenário (`medir.ps1`) | RAM privada (média / pico / final) | CPU média | CPU pico | Threads |
|---|---|---|---|---|
| YouTube Music trocando de música a cada 20 s, 10 min (~30 trocas, nenhuma trava) | 18,8 / 19,6 / 18,9 MB | 0,21% | 2,38% | 39 |
| Comparação, música pausada, 3 min — versão **antiga** | 15,6 / 16,2 / 16,0 MB | 0,04% | 0,80% | 25 |
| Comparação, música pausada, 3 min — versão **nova** | 13,7 / 16,1 / 16,1 MB | 0,08% | 0,81% | 32 |

- Nas mesmas condições a correção não aumentou a memória (16,0 → 16,1 MB no fim, dentro da variação).
- Com música trocando o tempo todo a ilha fica em ~19 MB e 0,2% de CPU (capa, letra e animação a cada troca).
- Testes de trava forçada: `VITRAL_TESTE=musica` (a parte da música trava 30 s) e
  `VITRAL_TESTE=interface` (a interface trava 30 s).

### Ilha refinada: temporizador, notch, bateria, barrinhas (10/12/2026)

Novidades: folga de 380 ms ao tirar o mouse, rodinha = volume, clique na barra pula a música, clique na
capa abre o player, próxima linha da letra, vidro tingido pela capa, temporizador, avisos de carregador e
bateria fraca, formato notch, tamanho, abrir só com clique, escolha de monitor, barrinhas que dançam.

| Cenário (`medir.ps1`, `--demo musica`, 2 min) | RAM privada (média / pico / final) | CPU média | CPU pico |
|---|---|---|---|
| Barrinhas **desligadas** (padrão) | 14,9 / 15,8 / 15,8 MB | 0,13% | 1,10% |
| Barrinhas ligadas, 30 quadros/s | 15,1 / 15,4 / 15,4 MB | 0,59% | 1,95% |
| Barrinhas ligadas, 24 quadros/s | 16,1 / 16,3 / 16,3 MB | 0,75% | 1,95% |

- RAM igual à versão anterior (~15–16 MB): as funções novas não gastam memória perceptível.
- As barrinhas que dançam custam ~0,5% de CPU **só enquanto a música toca** (cada quadro redesenha o vidro).
  Por isso ficam **desligadas por padrão**; quem quiser liga no menu. A diferença entre 24 e 30 quadros/s
  ficou dentro do ruído do PC em uso.
- Parado (sem música), nada mudou: a ilha só redesenha quando algo muda (o temporizador redesenha 1 vez por segundo enquanto está visível).

### Fase 1: dock + vigia + esconder a barra (10/12/2026)

| Cenário (`medir.ps1`, `--demo dock`, 2 min, parado) | RAM privada (média / pico / final) | CPU média | CPU pico | Threads |
|---|---|---|---|---|
| Ilha + dock (15 apps, ícones carregados, música real) | 17,6 / 18,0 / 17,5 MB | 0,00% | 0,00% | 28 |

- O dock custa ~2,7 MB a mais que a ilha sozinha (~15 MB). Meta do núcleo: ≤ 40 MB.
- Parado, o dock não redesenha nada (0% de CPU); só anima com o mouse em cima ou quando um app abre/fecha.
- `vitral-guard.exe` (vigia) é um processo separado, só Win32, ligado apenas quando a barra do Windows está escondida.
- Teste automático: esconder a barra → matar o Vitral à força → o vigia devolveu a barra em < 2 s e apagou o estado salvo.

### Fase 2: barra superior + bandeja + painéis; miniaturas no dock (10/12/2026)

Medido no PC em uso (navegador e vídeo abertos), `medir.ps1`, 1,5 min cada, mesmas condições:

| Cenário | RAM privada (média / pico) | CPU média | CPU pico |
|---|---|---|---|
| Ilha + dock (barra superior desligada) | 19,6 MB | 0,05% | 1,23% |
| Ilha + dock + **barra superior + bandeja** (12 ícones) | 23,7 / 25,4 MB | 0,27% | 1,14% |

- A barra superior com a bandeja custa ~4 MB e ~0,2% de CPU. Total com tudo ligado: ~24 MB (meta do núcleo ≤ 40 MB).
- **Correção importante achada nesta medição:** o Windows junta numa só "área alterada" o que a barra e a ilha
  desenham juntas; a captura achava que era mudança de verdade e tudo se redesenhava ~45 vezes por segundo
  (1,5% de CPU). Agora (1) essa junção é reconhecida como nossa e (2) cada parte (ilha, dock, barra) só
  redesenha quando a mudança é atrás dela. Resultado: de ~2.700 para ~200 quadros por minuto, e a ilha + dock
  também ficaram mais leves (0,41% → 0,05%).
- Painéis (controles, calendário), dicas e miniaturas do dock são janelas criadas ao abrir e destruídas ao
  fechar: fechados, não gastam nada. A imagem das miniaturas é desenhada pelo próprio Windows (DWM).
- Teste de segurança com a bandeja ligada: barra do Windows escondida → Vitral **morto** → barra devolvida em < 2 s;
  Vitral **travado** (`VITRAL_TESTE=interface`) → o vigia devolveu a barra e o "ocultar automaticamente" original.
  Se o Vitral travado estiver segurando a conversa com o Explorer (a bandeja passa por ele), o vigia espera no
  máximo 3 s e, se preciso, fecha o Vitral para devolver a barra.


## 10/12/2026 — Dock refinado, barra do Windows sempre escondida, funções para vibe coders (Win 10, release)

`scripts\medir.ps1 -Processo vitral -Minutos 3`, tudo ligado (dock, barra com bandeja, ilha, produtividade,
uso das IAs, servidores abertos), parado:

| Cenário | RAM privada (média / pico) | CPU média | CPU pico |
|---|---|---|---|
| Tudo ligado, parado | 20,9 / 21,5 MB | 0,03% | 0,33% |

- Dentro das metas (núcleo ≤ 40 MB; tudo ≤ 80 MB). A leitura de 86 MB vista antes era "bytes privados"
  (inclui memória reservada do driver de vídeo), não a "memória privada em uso" que é a medida oficial.
- Uso das IAs: leitura de arquivos num thread curto a cada 1 min; servidores abertos: tabela de portas
  do Windows a cada 10 s, também num thread curto. Nada fica rodando entre as leituras.
- A pergunta ao Windows sobre tela cheia/jogo agora é feita num thread à parte: ela chegava a prender a
  interface por 7–9 s.

- Com a **busca rápida** (Fase 5, primeira parte) ligada e fechada: 23,3 MB, 0,04% CPU (2 min).
  O aumento de ~2 MB vem do histórico de cópias (até 40 textos) e da lista de apps guardada depois
  da primeira busca. A janela da busca só existe enquanto está aberta.
- Fase 5 completa (busca + arquivos pelo Everything + prateleira + imagens copiadas + Iniciar):
  21,1 MB médio (pico 21,5), 0,02% CPU. Com o Everything aberto não há lista própria de arquivos;
  sem ele, a lista (até 40 mil nomes) só existe enquanto a busca está aberta.

## 10/12/2026 — Fase 6: Alt+Tab do Vitral, organizar janelas, áreas de trabalho e regras (Win 10, release)

`scripts\medir.ps1 -Iniciar target\release\vitral.exe -Minutos 2 -Rotulo fase6-parado`, tudo ligado, parado:

| Cenário | RAM privada (média / pico) | CPU média | CPU pico |
|---|---|---|---|
| Tudo ligado, parado (Alt+Tab, atalhos Win+Alt e regras ligados) | 20,7 / 21,1 MB | 0,04% | 0,49% |
| Depois de usar o Alt+Tab 15 vezes | 25,0 MB (estável) | — | — |

- O Alt+Tab só cria a janela enquanto o Alt está apertado; as miniaturas são do Windows (DWM), sem cópia
  de imagem para o Vitral. O vigia de teclado é um thread pequeno que só olha teclas.
- **Primeiro uso do Alt+Tab deixa ~4 MB** (reserva do driver de vídeo para uma janela de vidro grande).
  Antes da correção ficavam ~7 MB; agora, ao fechar o Alt+Tab ou a busca, o Vitral pede ao driver que
  devolva as sobras (`Trim`). Em 15 usos seguidos o valor não cresce (25,0 MB), então não é vazamento.
- Corrigida a conta interna de memória de vídeo: superfícies fechadas não eram descontadas (o monitor de
  consumo subia 3,6 MB a cada Alt+Tab, sem a memória real subir).
- Regras de janela: o vigia de janelas novas só existe quando há pelo menos uma regra.

## 10/12/2026 — Fase 7: faixa de jogos e navegador rápido (Windows 10, release)

Comparação com `scripts\medir.ps1`, cerca de 36 segundos por versão após 5 segundos de
aquecimento. Ilha, dock e barra superior ativos. Bandeja, clima, consulta de uso de IAs,
faixa de jogos e navegador desligados para comparar as duas versões no mesmo cenário.

| Versão | RAM privada (média / pico) | CPU média |
|---|---|---|
| Anterior à faixa e ao navegador | 18,4 / 18,6 MB | 0,00% |
| Com a faixa e o navegador disponíveis | 18,5 / 19,2 MB | 0,00% |

- A média subiu 0,1 MB no teste curto. Os dois resultados ficaram abaixo da meta de
  40 MB e 0,5% de CPU do núcleo.
- Em um teste separado, só com a ilha e uma página local, o Vitral usou 10,32 MB antes
  de abrir o navegador, 11,21 MB com ele aberto e 11,30 MB após fechar. Os seis
  processos do WebView2 somaram 68,83 MB com a página aberta e todos encerraram ao
  fechar. Uma reabertura seguida de fechamento imediato também manteve o Vitral ativo.
- A faixa abriu em uma janela de teste sem bordas, atualizou os números sem pegar o
  foco e fechou ao sair de tela cheia. O laboratório DirectX registrou uma amostra de
  65 FPS, CPU 13% e GPU 5%. A janela de teste sem DirectX exibiu um traço no campo de FPS.
- O build release e os testes do workspace passaram. Os testes gráficos foram executados
  no Windows 10 (build 19045). Windows 11, jogos em produção e o comportamento de
  memória por uma hora ficam para uma rodada posterior.

## 10/12/2026 — Refinamento visual, agentes e Configurações (Windows 10, release)

Comparação com `scripts\medir.ps1`, cerca de 40 segundos por versão após 6 segundos
de aquecimento. Ilha, dock e barra superior ativos, com a mesma configuração nas
duas versões. Bandeja, clima, consulta de IAs e faixa de jogos desligados.

| Versão | RAM privada (média / pico) | CPU (média / pico) |
|---|---|---|
| Fase 7 | 18,7 / 18,8 MB | 0,012% / 0,16% |
| Interface refinada | 18,8 / 19,4 MB | 0,029% / 0,33% |

- Na amostra curta, a média subiu 0,1 MB e 0,017 ponto percentual de CPU. A medição
  ficou abaixo de 40 MB e 0,5% de CPU; não foi feito teste prolongado nesta rodada.
- 65 testes automatizados passaram. Foram verificados no Windows 10 a gravação de
  contraste, movimento e tamanho, o menu **Mais** em um monitor de 1080 px de largura
  e três avisos de agentes, incluindo dois projetos distintos do Codex.
- Teste manual: abra **Ctrl+Alt+Shift+S**, experimente a prévia de tamanho e contraste,
  confira o menu **Mais** em uma tela estreita e passe o mouse sobre um app aberto no
  dock para ver a miniatura.

## 10/12/2026 — Visual anterior e refração do Vidro Líquido (Windows 10, release)

Comparação com `scripts\medir.ps1`, cerca de 24 segundos por versão, com ilha, barra e
dock ligados. Bandeja, clima, consulta de IAs e faixa de jogos desligados.

| Versão | RAM privada (média / pico) | CPU (média / pico) |
|---|---|---|
| Antes do refinamento visual | 18,4 / 18,6 MB | 0,016% / 0,16% |
| Visual restaurado e refração ajustada | 18,7 / 19,0 MB | 0,030% / 0,16% |

- A refração diminui em direção ao centro das formas finas. A separação de cores fica
  concentrada no contorno, usando as mesmas três leituras do fundo, sem passe de renderização extra.
- O build release e 65 testes automatizados passaram. Comparei a ilha de música com a
  versão anterior e conferi o dock ampliado.
- O autoteste DDA confirmou alinhamento e exclusão da janela da captura. O monitor
  lateral passou o teste completo. No principal, o laboratório sinalizou atividade
  contínua de captura tanto antes quanto depois da mudança (31 e 29 quadros relevantes/s).

## 11/12/2026 — Fim da Fase 7 e Fase 8 (celular), Windows 10, release

`scripts\medir.ps1 -Processo vitral -Minutos 10`, com a configuração do dia a dia do Thiago
(ilha, barra, dock, bandeja e uso das IAs ligados; faixa de jogos e celular desligados).

| Cenário | RAM privada (média / pico) | CPU (média / pico) |
|---|---|---|
| Fase 7 completa, parado 10 min | 24,6 / 24,9 MB | 0,056% / 0,49% |

- A diferença para as amostras de 18–19 MB acima vem da configuração: aquelas mediram
  com bandeja, clima e uso das IAs desligados.
- Navegador rápido: antes 22,1 MB → aberto 23,3 MB → fechado 5,9 MB (8,5 MB depois de
  2 min). Antes do ajuste sobrava +1,6 MB; agora, 3 s depois de fechar, o Vitral compacta
  a memória e a devolve ao Windows. Os 6 processos do WebView2 terminam todos.
- Faixa de jogos: agora também em jogos em janela (Ctrl+Alt+Shift+F com o jogo na frente).
  Com o glass-lab em janela mostrou FPS, CPU e GPU. Sem permissão do Windows a faixa mostra
  "FPS sem permissão" e o menu oferece pedir a permissão uma vez.
- Celular ligado: +1 MB e 1 thread (com uma transferência de 2,5 MB feita). Desligado:
  a thread termina, a porta 47070 fecha e a memória volta.
- Testes: 12 novos do celular (vetores oficiais de SHA-256, HMAC e ChaCha20; Rust e
  JavaScript produzindo os mesmos bytes; nomes de arquivo seguros; só rede local).
  Teste de ponta a ponta com um cliente que usa o mesmo JavaScript da página: arquivo de
  2,5 MB ida e volta idêntico; pedido repetido, chave errada e relógio fora recusados.


## 11/12/2026 — Fases 9, 10 e 11 (área de trabalho, notificações, acabamento), Windows 10, release

| Cenário | Ferramenta | RAM privada (média / pico) | CPU (média / pico) | Meta |
|---|---|---|---|---|
| Núcleo, módulos extras desligados, 1 min | medir.ps1 | 22,9 / 23,2 MB | 0,007% / 0,16% | ≤ 40 MB, < 0,5% ✅ |
| Dia a dia do Thiago (ilha, barra, dock, bandeja, IAs), 5 min | medir.ps1 | 22,8 / 23,1 MB | 0,013% / 0,33% | ≤ 40 MB ✅ |
| Todos os módulos (Aurora, widgets, CPU/memória, barrinhas, celular, faixa de FPS), 5 min | medir-arvore.ps1 (só o Vitral; o vigia soma ≈1 MB) | 32,5 / 33,0 MB | 0,39% / 1,38% | ≤ 80 MB, < 1% ✅ |
| Papel de parede Aurora + widgets (Fase 9), 1 min | medir.ps1 | 28,8 / 29,3 MB | 0,043% / 0,32% | — |
| Papel de parede em vídeo + widgets (Fase 9), 2 min | medir.ps1 | 66,1 / 71,8 MB | 0,65% / 1,78% | + até 40 MB ✅ (+37 MB) |
| Menu de vidro aberto | Gerenciador de Tarefas | +≈1 MB enquanto aberto | — | volta ao fechar |

- Com todos os módulos, a maior parte da CPU vem das barrinhas que dançam com o som e da
  Aurora animada; as duas são opcionais e ficam desligadas por padrão.
- O vídeo pausa quando fica coberto por janelas e em tela cheia; os 0,65% de CPU são com o
  vídeo visível, decodificado pela placa de vídeo.
- Itens novos sem custo medido parado: dock nas bordas e estilo barra, pilhas de pastas,
  perfis, pacotes de ícones, temas instaláveis, ilha nas laterais e indicador do teclado
  (só desenham quando mudam; o teclado é conferido junto do relógio da barra, a cada 2 s).
- O calendário do Windows só funciona no Vitral instalado pelo pacote. Neste PC o serviço de
  agenda do Windows está desligado (erro 0x80070422), então a agenda segue pelos links ICS.
- Desfoque do próprio Windows atrás do vidro (modo Economia): testado e **não adotado** no
  Windows 10, porque o desfoque do sistema cobre o retângulo inteiro da janela (não só a forma
  do dock/barra/ilha) e borrava partes da área de trabalho. O modo Economia continua com o
  vidro estático próprio, sem captura. No Windows 11 o Acrylic do sistema precisa ser testado
  num PC com Windows 11.

### Teste de 1 hora (memória estável), dia a dia do Thiago
`medir.ps1 -Minutos 60 -Intervalo 10`, sem mexer no PC: início 24,6 MB → fim 26,8 MB (pico 27,1 MB),
CPU média 0,05%, threads 30–34, handles 703–750.
A única subida (+2 MB e +40 handles) foi um degrau entre os minutos 15 e 20, quando chegou a
primeira notificação do Windows (o Windows carrega uma vez os componentes de notificação);
depois disso ficou plano por 35 minutos (26,3–26,8 MB). **Sem vazamento.** ✅

### Comparação com os concorrentes
Ainda não medida: Dock Productivity, NotchPixel e Seelen UI não estão instalados neste PC.
Como medir do mesmo jeito: [docs/COMPARAR.md](docs/COMPARAR.md) (`scripts\medir-arvore.ps1`,
que soma também os processos do WebView2).

| Programa | RAM privada (soma dos processos) | CPU parado |
|---|---|---|
| Vitral (dia a dia) | 23,6 MB (Vitral + vigia) | 0,06% |
| Seelen UI | a medir | a medir |
| Dock Productivity | a medir | a medir |
| NotchPixel | a medir | a medir |

## 11/12/2026 — Painéis separados, lupa, idiomas, IAs e avisos só na ilha

Vitral normal (dock + barra + ilha + bandeja + clima + IAs), parado, 5 min, build release, Win 10 19045.

| Medida | Valor | Meta |
|---|---|---|
| RAM média (Private Working Set) | 27,1 MB | ≤ 40 MB |
| RAM pico | 29,1 MB | — |
| CPU média | 0,31% | < 0,5% |

Sem piora: a varredura de portas dos servidores locais agora só roda se a opção estiver ligada (desligada
por padrão), e tirar o balão do Windows da tela custa só um `SetWindowPos` por aviso.
CSV: `medicoes/vitral-2026-12-11_11-31-32.csv`.

### 11/12/2026 — depois dos testes com o mouse (arrastar até o dock escondido, grupo vazio)
Vitral completo parado, 3 min (Win 10, 3 monitores): **RAM privada média 23,3 MB (pico 23,5 MB)**,
CPU média 0,09% (pico 0,49%). Sem piora: o alvo de arrastar não custa memória perceptível.

### 11/12/2026 — casinha, ícones das IAs, conectar o Claude, notch padrão
Vitral recém-aberto, 2 min: **RAM privada média 20,9 MB** (pico 32,0 MB na abertura), CPU média 0,47%
(inclui a abertura). Sem piora: os 3 ícones das IAs são carregados uma vez e o menu Iniciar é lido uma vez,
fora da interface.

### 11/12/2026 — IAs em um bloco só por IA; Gemini/Antigravity pelo Antigravity CLI
Vitral aberto há 5 min, 3 min de medição: **RAM privada média 23,6 MB, final 18,9 MB** (o pico de 39 MB
logo depois de abrir foi devolvido pelo Windows), CPU média 0,43% (mediana 0,32%). Sem piora no estado parado.
A consulta do Gemini roda o `agy` à parte, no máximo uma vez a cada 3 min e só com a opção ligada; a memória
dele não entra na do Vitral e some quando ele termina.

### 12/12/2026 — referência inicial da fase 12

Instância que já estava aberta (anterior à mudança do vigia), 1 min com amostragem a cada 3 s.
Foram 15 amostras, com **57,9 MB de RAM privada média** (58,0 MB de pico) e
**3,169% de CPU média** (4,17% de pico). A sessão estava em uso, com uma compilação
e uma revisão no Antigravity durante parte da coleta. Configuração e carga da interface
não foram controladas. A coleta não valida as metas em repouso nem mede a mudança do vigia.

O executável novo foi compilado e separado em `target/fase12` porque a instância anterior
mantinha `target/release/vitral.exe` em uso. Comparação com o novo processo pendente em
condições equivalentes. CSV local: `medicoes/vitral-fase12-referencia-2026-12-12_13-08-35.csv`.

## 2026-12-12 — Área de trabalho e múltiplos monitores

Funções novas que não gastam nada parado: organizar/esconder ícones e guardar arranjos usam a interface do Explorer
só quando pedidos; os grupos de vidro gastam só o tamanho de cada painel; papel de parede por monitor e panorâmico
ficam com o próprio Windows; a ilha "seguindo o mouse" usa o timer de 2 s que já existia.

| Build | RAM média | Pico | CPU média | CSV |
|---|---|---|---|---|
| + área de trabalho (4 min) | 23,9 MB | 25,5 MB | 0,058% | `medicoes/vitral-2026-12-12_18-13-15.csv` |
| + múltiplos monitores (4 min) | 24,2 MB | 26,3 MB | 0,284% | `medicoes/vitral-2026-12-12_21-03-20.csv` |
| + temas, conta-gotas, editor visual, ferramentas de arquivos, notas, régua, leitura, expansor, calendário ampliado (3 min) | 23,9 MB | 27,5 MB | 0,042% | `medicoes/vitral-2026-12-12_21-46-04.csv` |
| + captura própria, janelas no lugar ao reconectar monitores, Configurações reorganizadas (busca, prévia, Desfazer, etiquetas de consumo) (4 min) | 24,6 MB | 25,9 MB | 0,037% | `medicoes/vitral-2026-12-12_23-01-55.csv` |

Dentro das metas do núcleo (40 MB, < 0,5%). A diferença de CPU entre as medições é o uso do PC durante a coleta (tela mudando atrás do vidro).
As ferramentas novas (notas, régua, modo leitura, expansor de texto, monitor de internet) só existem quando usadas ou ligadas: parado, 0 MB e nenhuma thread a mais.
## 2026-12-12 — Correção do consumo (vidro, bandeja e memória)

Três causas encontradas com um contador de mensagens novo (só liga com `VITRAL_PERFIL=1`) e o tempo de CPU por thread:
1. A captura do vidro lia até 60 quadros por segundo mesmo quando a mudança da tela não ficava atrás das nossas janelas.
   Agora espera 66 ms nesses casos e no máximo ~30 leituras por segundo nos outros (o Windows junta o que mudou).
2. Um programa da bandeja reenviava o mesmo ícone a cada segundo e a barra inteira era redesenhada. Agora só
   redesenha se os pixels do ícone mudarem ou ele aparecer/sumir.
3. Fundo mudando sem parar atrás do vidro: depois de 1 s assim, no máximo 4 redesenhos por segundo
   (mudanças curtas continuam na taxa do monitor). E a memória é devolvida 3 s depois de fechar menus, painéis e a busca.

Mesmo PC e mesmas condições (Antigravity aberto, tela mudando), 4 min recém-aberto:
**25,2 MB de RAM privada média** (26,1 MB de pico) e **0,327% de CPU média** (2,41% de pico). Antes: 28,9 MB e 0,83%.
De volta às metas do núcleo. CSV: `medicoes/vitral-2026-12-12_17-58-44.csv`.
## 2026-12-12 — Command, áudio, área de transferência 2.0, captura e central de saúde

Build release com o Vitral Command, a central de áudio (entrada, perfis, Restaurar), a área de transferência 2.0,
a captura (print atrasado, OCR, print fixado) e a central de saúde (uma amostra a cada 5 min, só na memória).
Nada disso fica verificando sozinho quando não está em uso.

- **Recém-aberto, 3 min:** **28,9 MB de RAM privada média** (29,7 MB de pico) e **0,83% de CPU média** (2,54% de pico).
  Nenhuma das 71 amostras ficou abaixo de 0,05%: alguma coisa na tela estava mudando o tempo todo (o Antigravity
  aberto atrás do vidro). Primeiro quadro em 1847 ms (primeira abertura depois da compilação).
  CSV: `medicoes/vitral-2026-12-12_17-22-15.csv`.
- **Com o Thiago usando o PC (≈ 12 min, build sem captura e saúde):** a RAM foi de 26 MB a 41,5 MB (pico 41,8 MB),
  em degraus que coincidem com menus, o painel de som, o dock trocando de monitor e a recriação da captura do vidro.
  CPU média de 0,58% nos últimos 6 min. CSVs: `medicoes/vitral-2026-12-12_17-07-08.csv`, `…17-09-17.csv`, `…17-11-27.csv`.

**Aviso:** a CPU parada (0,83%) e o pico de RAM em uso (41,8 MB) passaram das metas do núcleo (< 0,5% e ≤ 40 MB).
A medição não foi feita com o PC parado, então não dá para separar o que é o Vitral e o que é a tela mudando atrás do vidro.
Próximo passo: medir com o PC parado e, se a RAM continuar subindo em degraus, devolver a memória dos menus e painéis
quando eles fecham. A central de saúde nova mostra se a memória sobe ao longo do dia.
## 2026-12-12 — Vitral Flow (automações)

Build release com o Vitral Flow e os ajustes da ilha (agentes junto com a música, "Foco restante", entrada suave).
Flow ligado, com as 9 receitas prontas desligadas (o padrão). Nada novo fica verificando: os avisos vêm do
Windows e o horário usa um único temporizador. 2 minutos com o PC sem uso pesado: **25,3 MB de RAM privada média**
(28,2 MB de pico) e **0,144% de CPU média** (2,7% de pico). Nenhuma piora em relação à Ilha 2.0.
Primeiro quadro em 995 ms. CSV: `medicoes/vitral-2026-12-12_16-38-57.csv`.

## 2026-12-12 — Ilha 2.0 (atividades simultâneas)

Build release novo (inclui as mudanças do vigia e da conversão em segundo plano), Vitral recém-aberto,
com o vigia de atividades ligado (cópias, instaladores, downloads e bateria dos periféricos).
3 minutos com o PC sem uso pesado: **27,3 MB de RAM privada média** (29,5 MB de pico) e
**0,255% de CPU média** (2,58% de pico). Dentro das metas do núcleo (≤ 40 MB, < 0,5%).
Primeiro quadro em 1055 ms. CSV: `medicoes/vitral-2026-12-12_16-03-14.csv`.

## 2026-12-15 — Luz noturna, modo que segue o sol, ícones animados, lixeira, busca que entende e IA no texto

Build release novo, Vitral recém-aberto, tudo ligado como no dia a dia (barra, dock, ilha, bandeja, clima,
uso das IAs). 2 minutos parado: **23,0 MB de RAM privada média** (23,6 MB de pico) e **0,003% de CPU média**
(0,17% de pico). As novidades não rodam nada parado: a luz noturna confere a cada 2 s junto com o que já
existia, os ícones só animam por ~1 s depois de uma mudança, a lixeira é avisada pelo próprio Windows e a IA
só roda quando a pessoa pede (o Claude Code roda fora do Vitral e fecha ao terminar).
Primeiro quadro em 791 ms. CSV: `medicoes/vitral-2026-12-15_17-23-41.csv`.

## 2026-12-15 — Assistente (Vidro Líquido, voz e 9 destinos)

Build release novo, tudo ligado como no dia a dia, assistente no modo "pelo atalho" (fechado). 2 minutos:
**25,0 MB de RAM privada média** e **0,23% de CPU média** (3,2% de pico). Não foi um momento parado: a música
tocava e o dock trocou de monitor algumas vezes; sem uso, o assistente fechado não roda nada (só o atalho fica
registrado). Aberto, ele usa uma janela de vidro como a busca e anima só enquanto ouve ou pensa (≈30 quadros/s,
para de vez ao terminar); o microfone usa o reconhecimento de fala do Windows numa thread que só existe
enquanto ouve. O modo "fixo na área de trabalho" mantém essa janela sempre criada: ainda falta medir quanto
ela soma (estimativa: poucos MB, como a busca aberta). Primeiro quadro em 1397 ms (recém-compilado).
CSV: `medicoes/vitral-2026-12-15_19-06-57.csv`.

## 2026-12-15 — Ilha imersiva: abas, player novo e fundo com as cores da capa

Build release novo, música tocando no navegador, ilha usada de verdade (todas as abas abertas e fechadas).
2 minutos: **13,4 MB de RAM privada** e CPU média perto de 0 (picos de até 7% só nos cliques e na
animação de abrir). O fundo colorido usa a capa reduzida a 12×12 pixels (576 bytes) esticada pela GPU; a
barra ondulada e o fundo só andam quando a ilha já redesenha (barrinhas do som ou 1 vez por segundo).
As listas (avisos, copiados, prateleira, saídas de som) só são montadas com a ilha aberta.
CSV: `medicoes/vitral-2026-12-15_19-30-18.csv`.

## 2026-12-15 — Vidro mais refinado, transições suaves e notas na ilha

Build release novo, uso normal. 2 minutos: **22,6 MB de RAM privada média** e **0,035% de CPU média**.
O shader do vidro ganhou curva de lente suave, brilho no topo, sombra na borda de baixo e contorno fino,
tudo no mesmo passe (sem textura nem passe a mais). As molas da ilha ficaram um pouco mais amortecidas,
o conteúdo esmaece ao trocar de aba e o tracinho da aba desliza; nada disso roda parado.
A aba Notas usa a caixa de texto já existente e as notas da produtividade (sem memória nova relevante).
CSV: `medicoes/vitral-2026-12-15_22-21-35.csv`.

## 2026-12-16 — Dock abre janelas com mais firmeza, celular com mais funções, Explorer travado não trava o Vitral

Build release novo, uso normal. 2 minutos: **22,4 MB de RAM privada média** e **0,003% de CPU média**.
Dock: animações novas (onda ao abrir, pulos que diminuem e pousam suaves, "pop" quando a janela chega,
aperto com mola) só rodam durante a animação. Celular: o PC monta um retrato pequeno (texto JSON) só quando
a página pede, a cada 2 s com a aba aberta; desligado continua 0 MB. A checagem "Explorer respondendo?"
custa uma mensagem por segundo com limite de 250 ms.
CSV: `medicoes/vitral-2026-12-16_00-09-59.csv`.

## 2026-12-16 — Busca das configurações mais esperta e notas da ilha com rolagem

Build release novo, uso normal. 2 minutos: **22,8 MB de RAM privada média** e **0,007% de CPU média**.
A busca só roda enquanto se digita nas Configurações (lista fixa de sinônimos, sem memória nova);
a rolagem das notas só redesenha ao mexer a rodinha.
CSV: `medicoes/vitral-2026-12-16_00-22-26.csv`.

## 2026-12-16 — Grade de todos os apps refinada e atalhos novos no dock

Build release, uso normal, grade fechada. Duas medições de 2 minutos: **22,9 MB / 0,081%** (um pico isolado
de 1,7% numa amostra; as outras quase todas em zero) e **23,7 MB / 0,013%**.
A grade só anima enquanto está aberta e para de redesenhar quando a rolagem e o destaque assentam.
CSV: `medicoes/vitral-2026-12-16_00-38-08.csv`, `medicoes/vitral-2026-12-16_00-40-28.csv`.

## 2026-12-16 — Acabamento do dock, da ilha e da grade

Build release, uso normal. 2 minutos: **23,1 MB de RAM privada média** e **0,032% de CPU média**.
A etiqueta com o nome no dock anima por 140 ms e para; a fonte dos nomes da grade é criada uma vez.
CSV: `medicoes/vitral-2026-12-16_00-50-20.csv`.

## 2026-12-16 — Miniaturas do dock refinadas e Alt+1 a Alt+9

Build release, uso normal. 2 minutos: **22,6 MB de RAM privada média** e **0,006% de CPU média**.
Os atalhos são do próprio Windows (RegisterHotKey, sem gancho novo); as miniaturas só animam por 160 ms ao abrir.
CSV: `medicoes/vitral-2026-12-16_00-59-03.csv`.

## 2026-12-16 — Números ao segurar Alt, recentes, separadores, mais usados, busca nas notas e tema claro

Build release, uso normal. 2 minutos: **23,4 MB de RAM privada média** e **0,008% de CPU média** (pico 0,32%).
Os arquivos recentes só são lidos ao abrir o menu do app; os números do dock só desenham com o Alt segurado.
CSV: `medicoes/vitral-2026-12-16_01-22-55.csv`.

## 2026-12-17 — Apps portáteis, botão direito do Explorer e ordem dos fixados na grade

Build release, uso normal, medido 3 minutos depois de abrir. 2 minutos: **25,2 MB de RAM privada média** (pico 25,6) e **0,09% de CPU média** (pico 1,7%).
Isso é 1,8 MB e 0,08 ponto de CPU a mais que a medição anterior (23,4 MB, 0,008%), que foi feita com o app aberto havia mais tempo. O arrastar na grade só roda com a grade aberta; ler a pasta dos portáteis só acontece ao abrir a grade. Medir de novo depois de 1 h aberto.
CSV: `medicoes/vitral-2026-12-16_23-59-05.csv`.

## 2026-12-17 — Charme: boas-vindas, troca de tema animada, sons do vidro, ícones tingidos, pulso com a música e prévia rápida

Build release, logo depois de abrir (com as boas-vindas na tela). 3 minutos: **24,6 MB de RAM privada média** (pico 25,7) e **0,007% de CPU média** (pico 0,16%).
Menos que a medição anterior (25,2 MB, 0,09%). Sons, ícones tingidos e pulso vêm desligados; os sons só carregam o winmm.dll no primeiro toque; a prévia e as boas-vindas não gastam nada fechadas; o pulso só roda (33 ms) com a opção ligada e música tocando.
CSV: `medicoes/vitral-2026-12-17_07-07-58.csv`.

## 2026-12-17 — Player completo: aleatório, repetir, ±10 s, velocidade, vários players, volume só do player, saída de som, timer para dormir, mini player, capa animada e atalhos

Build release, uso normal. Em repouso (3 min): **17,5 MB de RAM privada média** (pico 18,0) e **0,03% de CPU média** (pico 0,48%).
Medição anterior: 24,6 MB, 0,007%. Uma primeira medição com o Thiago usando a ilha e o dock deu 3% de média (picos de 18%) por causa das animações em uso; em repouso volta a 0%.
O timer para dormir só acorda (1 s, 200 ms ao abaixar o som) enquanto está ligado; o mini player só existe aberto e redesenha 1 vez por segundo tocando; a troca de capa anima 0,45 s; as teclas do player só ficam registradas com o mouse sobre a ilha aberta.
CSV: `medicoes/vitral-2026-12-17_08-01-43.csv`.

## 2026-12-17 — Fluidez: sem tranco no início das animações, molas em passos finos, realce do mouse suave, painéis com entrada animada

Build release, 3 min com uso leve: **16,0 MB de RAM privada média** (pico 27,9 logo ao abrir) e **0,13% de CPU média** (pico 2,8%).
Anterior: 17,5 MB / 0,03% em repouso. A entrada dos painéis é animada pelo compositor do Windows (sem quadros nossos); o realce do mouse só pede quadros por ~0,2 s depois de mudar.
CSV: `medicoes/vitral-2026-12-17_18-06-51.csv`.

## 2026-12-17 — Engrenagem na grade de apps, onda do player lisa, painel de energia e aba Controles no estilo central de controle

Build release, 3 min com o Thiago usando o PC: **17,2 MB de RAM privada média** (pico 19,6) e **0,63% de CPU média**, mas mediana 0% (10 de 73 amostras acima de 0,5%, nos momentos de uso).
Anterior: 16,0 MB / 0,13% com uso leve. A onda do progresso antes só andava 1 vez por segundo (dava os "pulinhos"); agora anda a ~30 quadros por segundo **só** com a ilha aberta e a música tocando, num número inteiro de quadros do monitor. As barrinhas da pílula foram de 24 para ~30 quadros por segundo (24 num monitor de 60 Hz dava ritmo desigual).
CSV: `medicoes/vitral-2026-12-17_19-47-08.csv`.

## 2026-12-17 — Ícones da barra vivos, bordas do vidro sem degrau, devolução de memória ao abrir

Build release em repouso, logo depois de abrir: antes **28,4–28,9 MB** (o Vitral só devolvia a memória sobrando da montagem depois que alguém abria e fechava um menu; nas medições anteriores o Thiago estava usando o PC, então isso acontecia). Agora ele devolve sozinho 12 s depois do primeiro quadro: **8,9 MB de média nos 3 min seguintes** (sobe aos poucos, 11,3 MB no fim, conforme as páginas voltam a ser usadas) e **0,03% de CPU**.
Os ícones crescem/afundam com o realce que já existia (quadros só por ~0,2 s depois de o mouse mudar); o pulinho do volume dura 0,38 s.
CSVs: `medicoes/vitral-2026-12-17_20-27-25.csv` (antes), `medicoes/vitral-2026-12-17_20-33-26.csv` (depois).

## 2026-12-17 — Animações de fechar, Central de controle, dock e relógio animados, teclado nos painéis

Build release em repouso, começando 25 s depois de abrir, 3 min: **11,8 MB de média** (11,3 → 12,0 MB, pico 12,7 MB) e **0,05% de CPU** (pico 1,3%).
Anterior: 8,9 MB de média (11,3 MB no fim). O fim da medição ficou parecido (12,0 contra 11,3 MB): a média subiu porque esta começou mais tarde (25 s, contra 12 s), quando a memória já tinha voltado a ser usada. Continua muito abaixo da meta de 40 MB.
O que foi adicionado não gasta nada parado: as animações de fechar são feitas pelo compositor do Windows (a janela que some fica viva só 0,15 s); o relógio anima 0,42 s por minuto; o realce do dock e da busca anima só enquanto o mouse se mexe; o marcador do progresso só desliza com a ilha aberta tocando música (já estava a ~30 q/s nesse caso).
CSV: `medicoes/vitral-2026-12-17_21-01-52.csv`.

## 2026-12-17 — Aberturas suaves em mais janelas, cores da música no dock e na Central de controle, movimento reduzido completo

Build release, 3 min **com o Thiago usando o PC e música tocando** (trocou de música, pulou trechos, trocou a saída de som, abriu abas da ilha): **14,0 MB de RAM privada média** (pico 34 MB num momento de uso; 17,6 MB no fim) e **3,7% de CPU média, mediana 2,5%** (38 de 73 amostras acima de 0,5%).
**Não serve de comparação com o repouso** (0,05% na medição anterior): com a ilha aberta tocando, a onda do progresso anda a ~30 quadros por segundo de propósito. Repetir com o PC parado.
O que foi adicionado não gasta nada parado: a cor da música só redesenha o dock/Central por 0,8 s quando a música troca ou para; a abertura da busca/grade é feita pelo compositor do Windows; no movimento reduzido o assistente, os menus e a grade deixam de redesenhar durante as animações.
CSV: `medicoes/vitral-2026-12-17_22-54-09.csv`.

## 2026-12-22 — Dock sem redesenho à toa, monitores arrumados uma vez só

Medição curta, a pedido do Thiago: só o dock e a ilha em demonstração (`--demo dock-lupa`), 55 s, mouse simulado em cima do dock: **0,014% de CPU** e **16 quadros em 75 s**. RAM de 1,4 a 1,8 MB depois de devolver a memória; **não serve de comparação** com o uso normal (barra, busca, bandeja e demais módulos desligados).
Antes, no uso real: um caso registrado no log de 20/12 deixou o dock preso na borda de outro monitor por ~20 h, desenhando ~45 quadros por segundo (4,55 milhões em 28 h).
Vitral instalado (versão anterior), ~36 h aberto: 194 MB reservados, ~1.010 identificadores e 41 threads em duas leituras, sem crescer entre elas. Falta repetir a medição de 1 h com a versão nova em uso.

## 2026-12-22 — Explorador de arquivos, papel de parede animado, menus e Configurações com animação

Medição curta (13 s, 18 amostras, três cenários ao mesmo tempo, vidro fixo, sem dock e sem barra). **Não serve de comparação** com o uso normal:

| Cenário | Em uso (pico) | Reservada (média) | CPU parado |
|---|---|---|---|
| Sem janela | 11,0 MB | 55,9 MB | 0,000% |
| Explorador em lista | 21,4 MB | 72,2 MB | 0,000% |
| Explorador em grade (miniaturas) | 19,8 MB | 68,6 MB | 0,029% |

O explorador soma cerca de 10 MB no pico, só aberto. No fim das amostras os três estavam abaixo de 0,5 MB em uso, porque o Vitral devolve a memória ao ficar parado.
Papel de parede animado: até 2 ms por quadro a 960×540 num teste isolado. **Falta medir** CPU, placa de vídeo e RAM na área de trabalho de verdade.
Teste de estresse (48 passos: troca de monitor e perda da placa de vídeo, simuladas): passou. Entre os passos 30 e 48: 810 → 813 identificadores, 41 → 41 objetos GDI, 73,5 → 75,5 MB reservados; pior passo 457 ms. A comparação passou a começar no passo 30 (era no 12), porque ~40 objetos GDI aparecem uma vez só, por volta do passo 27; em troca, os limites ficaram mais apertados.
Falta repetir a medição de 1 h com a versão nova em uso.

## 2026-12-24 — Correções do explorador e das travadas da barra

Medição curta (13 s, 7 amostras, três cenários ao mesmo tempo, vidro fixo, sem dock e sem barra), comparada com a de 22/12 feita do mesmo jeito:

| Cenário | Em uso (pico) | Reservada (média) | CPU parado |
|---|---|---|---|
| Sem janela | 10,9 MB (antes 11,0) | 55,8 MB (antes 55,9) | 0,000% |
| Explorador em lista | 20,5 MB (antes 21,4) | 70,6 MB (antes 72,2) | 0,000% |
| Explorador em grade | 19,0 MB (antes 19,8) | 69,0 MB (antes 68,6) | 0,000% |

Sem piora. Teste de estresse: passou (809 identificadores, 41 GDI, 75,1 MB reservados; pior passo 328 ms).
No registro do uso real (23 e 24/12), a tarefa de 2 s da barra segurou a tela 10 vezes, de 104 a 1.816 ms, sem usar processador. A pergunta ao Explorer podia esperar até 250 ms e agora não espera. As duas acima de 1,6 s ainda não têm causa provada: o registro passou a dizer qual passo demorou.

## 2026-12-25 — Gênio, dock por monitor, vidro leve, visão das janelas, neve e avisos no dock

**Ainda não medido no Windows.** O código foi escrito e testado fora do PC do Thiago, no Wine (Linux, sem placa de vídeo, build de depuração). RAM e uso da placa de vídeo no Wine **não valem** e não estão aqui. O que deu para conferir lá foi se algo trabalha parado:

| Cenário parado (12 s, build de depuração) | Quadros | CPU de um núcleo |
|---|---|---|
| Ilha escondida (3 leituras) | 0 | 0,25% |
| Depois do efeito gênio | — | 0,6% |

Desligados, os módulos novos não criam janela nem carregam DLL a mais (a `coremessaging.dll` só entra com o vidro Leve).
**Falta medir com `medir.ps1`:** núcleo com 1 dock (comparar com 12–25 MB de antes), com 3 docks (estimativa de 3–5 MB por dock extra), vidro Leve contra "Com refração", neve ligada, pico ao minimizar com o gênio e as até 8 fotos de janela guardadas (estimativa de 100–300 KB cada).

## 2026-12-27 — 0.10.0: barra do seu jeito, redes e aparelhos no painel, microfone e aviso de versão

Win 10, build release, as versões 0.9.0 e 0.10.0 abertas ao mesmo tempo, em demonstração (sem o dock e sem o uso real). Medida curta: 15 a 20 s parado, depois de 5 s.

| Cenário parado | 0.9.0 | 0.10.0 |
|---|---|---|
| Ilha e barra, memória reservada (2 cópias de cada) | 69,9 e 70,4 MB | 70,3 e 71,2 MB |
| Ilha e barra, CPU | 0% (dois pulsos de 16 ms e um de 141 ms) | 0% (nenhum pulso em 20 s) |

Na primeira rodada a 0.10.0 marcou 0,33% por um trabalho único da abertura; na segunda, foi a 0.9.0 que teve esse pulso. Parado, sem diferença.
A memória reservada não é a da meta (que é a memória privada em uso): durante a medida o Windows tinha recolhido quase tudo das quatro cópias (0,3 a 0,6 MB), então esse número não serve para comparar. No registro do próprio programa, com um painel aberto, a 0.10.0 usou de 16 a 19 MB.
Medida de 10 minutos no uso real: na entrada seguinte.

## 2026-12-28 — uso real da 0.10.0 e comparação curta da 0.10.1

`medir.ps1`, 10 minutos, 253 amostras, no Vitral 0.10.0 instalado e em uso normal (Win 10, 3 monitores, aberto havia 11 horas, com o que o Thiago usa ligado):

| Memória privada em uso | CPU |
|---|---|
| média 25,5 MB, pico 26,0 MB, começo 26,0 MB, fim 25,8 MB | média 0,086%, pico 1,64% |

Dentro das metas (40 MB e 0,5%) e sem crescer durante a medida.

0.10.1 contra a 0.9.0, em demonstração, 15 s parado:

| Cenário | 0.9.0 | 0.10.1 |
|---|---|---|
| Ilha, CPU | 0,025% | 0,000% |
| Ilha e barra, CPU | 0,222% | 0,124% |

A memória dessa medida curta não serve para comparar (o Windows recolheu quase tudo das quatro cópias: 0,3 a 0,6 MB).
**Falta medir:** 10 minutos da 0.10.1 no uso real, depois de instalada.

## 2026-12-28 — 0.11.0: jogos em tela cheia, widgets, explorador e reuniões

Win 10, build release final, 0.10.1 e 0.11.0 abertas ao mesmo tempo, em demonstração, depois de 14 s:

| Cenário | 0.10.1 | 0.11.0 |
|---|---|---|
| Ilha e dock, memória reservada | 24,4 MB | 24,4 MB |
| Ilha e barra, memória reservada | 25,4 MB | 26,0 MB |
| Ilha, CPU parado (15 s) | 0,024% | 0,024% |
| Ilha e barra, CPU parado (15 s) | 0,000% | 0,000% |

A memória reservada não é a da meta (memória privada em uso), mas serve para comparar versões, porque não some quando o Windows recolhe.
Diferença de até 0,6 MB, uma leitura de cada.

Jogo em tela cheia exclusiva (programa de teste Direct3D 11, `crates/render/examples/jogo_de_mentira.rs`, no monitor do dock e da ilha, 3 idas e voltas):

| Versão | Perdeu a tela cheia |
|---|---|
| 0.10.1 | 3 de 3 |
| 0.11.0 | 0 de 3 |

**Falta medir:** 10 minutos da 0.11.0 no uso real, os widgets soltos ligados e o explorador com dois lados e prévia. **Falta testar** jogos de verdade e o Windows 11.

## 2026-12-30 — 0.12.0: visualizador de fotos

Win 10, build release final, fotos de teste, uma leitura de cada. O visualizador é um processo à parte: fechado, 0 MB.
"Em uso" é a memória privada em uso (a da meta); "reservada" não some quando o Windows recolhe. CPU parado em 3 s.

| Cenário | Abre em | Em uso | Reservada | Depois de 5 s parado (em uso / reservada) | CPU parado |
|---|---|---|---|---|---|
| Foto de 6 MP | 0,13 s | 39,7 MB | 44,2 MB | 1,5 / 36,9 MB | 0,00% |
| Foto de 24 MP | 0,26 s | 46,2 MB | 50,8 MB | 1,5 / 43,4 MB | 0,00% |
| Foto de 24 MP com zoom | 0,27 s | 85,9 MB | 120,9 MB | 1,5 / 48,8 MB | 0,13% |
| Passar 9 fotos seguidas | 0,23 s | 65,4 MB | 69,9 MB | 10,2 / 40,0 MB | 0,26% |
| GIF tocando | 0,20 s | 25,1 MB | 29,4 MB | 9,4 / 29,4 MB | 0,13% |
| Editor de luz e cor | 0,19 s | 46,6 MB | 51,4 MB | 18,7 / 48,8 MB | 0,13% |

O 1,5 MB com a janela parada é o Windows recolhendo a memória; a reservada é a comparação honesta.

Dock e ilha, 0.11.1 e 0.12.0 abertas ao mesmo tempo, memória reservada, 4 leituras de cada: 56,3 a 57,3 MB contra 56,1 a 57,6 MB. Sem diferença (quem abre primeiro marca um pouco menos).
O `vitral.exe` passou de 5,8 para 6,6 MB no disco.

**Falta medir:** RAW, PSD e fotos acima de 24 MP, 1 hora de uso seguido e a 0.12.0 instalada no uso real. **Falta testar** no Windows 11.

## 2026-12-31 — 0.12.1: Win+D, ilha que encolhe com música e pasta de instalação

Dock e ilha paradas, 0.12.0 e 0.12.1 abertas ao mesmo tempo (duas de cada), memória reservada, em três rodadas: 59,0 a 60,5 MB contra 58,9 a 61,9 MB.
Memória privada em uso igual nas duas; CPU parada igual (0,00% nas duas rodadas com a tela parada). Sem diferença que passe da variação entre rodadas.
Testes: 352 passaram. **Falta testar:** o Win+D com as teclas de verdade e no Windows 11.

## 2027-01-01 — 0.12.2: visualizador em monitor estreito

Visualizador com a mesma foto e o painel Luz e cor, 0.12.1 e 0.12.2 intercaladas, 10 amostras de cada, memória reservada: média de 70,5 MB nas duas (69,4 a 71,5 contra 69,1 a 71,6). CPU parada 0,00% nas duas.
Testes: 354 passaram. Janela aberta nos três monitores com a escala fingida em 200%, 300% e 500%, sem fechar. **Falta testar:** um monitor com a escala do Windows em 200% de verdade e o Windows 11.
