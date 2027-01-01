# Testes manuais (para o Thiago)

Os itens marcados com "Claude conferiu" já foram testados com o mouse no seu PC (Windows 10);
vale repetir se quiser. Marque cada item depois de testar. Se algo der errado, mande o arquivo mais novo de
`%APPDATA%\Vitral\logs` e diga o que fez.

Abrir o Vitral:

```powershell
& "D:\Code\Software\Vitral\target\release\vitral.exe"
```

## Dock
- [ ] Arraste um atalho da área de trabalho e solte num espaço vazio do dock: ele fica fixado.
- [ ] Arraste um arquivo de texto e solte em cima do Bloco de Notas no dock: o arquivo abre nele.
- [x] Botão direito no dock → "Novo grupo de apps". Solte 2 ou 3 atalhos em cima do grupo.
      Clique no grupo: aparecem os apps; escolha um e ele abre. *(Claude conferiu em 11/12)*
- [x] Com o dock escondido (janela por cima), arraste um arquivo até a borda de baixo da tela:
      o dock aparece e dá para soltar o arquivo num ícone ou grupo. *(Claude conferiu em 11/12)*
- [x] Botão direito num app fixado (inclusive um app da Loja) → "Adicionar a um grupo" → o grupo: ele aparece na lista do grupo. *(Claude conferiu em 11/12)*
- [ ] Fixe uma pasta (botão direito → "Fixar uma pasta…"). Solte um arquivo em cima dela:
      o arquivo é copiado para a pasta (Ctrl+Z no Explorador desfaz).
- [ ] Botão direito → "Posição na tela": troque a borda (esquerda, direita, em cima) e volte para embaixo.
- [ ] Ainda em "Posição na tela": escolha o Monitor 2, depois volte para o 1.
- [ ] "Estilo barra (ocupa a borda toda)": liga e desliga.
- [ ] Perfis do dock: troque para o Perfil 2, fixe um app, volte para o Perfil 1.
- [ ] Num navegador fixado (Chrome/Edge): botão direito → abra um perfil específico.
- [ ] Botão direito num app → "Trocar o ícone…" e depois "Voltar ao ícone original".
- [ ] Badges: com o WhatsApp ou o Telegram aberto e uma mensagem nova, aparece o número no ícone.

## Barra superior
- [x] Com 2 idiomas de teclado, aparece "ENG BR" (ou parecido) ao lado do relógio; o clique abre a lista
      dos idiomas. Escolha outro e digite algo no Bloco de Notas para conferir. *(Claude conferiu em 11/12)*
- [ ] Botão direito na barra → "Mostrar uso de CPU, memória e rede": aparecem CPU, RAM, ↓ e ↑.
      Baixe algo e veja a velocidade subir.
- [ ] Clique na casinha (primeiro botão à esquerda): aparece a área de trabalho. Clique de novo: as janelas voltam.
- [x] Clique na lupa: abre o Iniciar do Vitral. Botão direito na lupa: menu do sistema. *(Claude conferiu em 11/12)*
- [x] Clique no Wi-Fi: só conexões (Wi-Fi, Bluetooth, Projetar, Modo avião, Ponto de acesso, VPN).
      Clique no som: só som. Clique na bateria: bateria e brilho. *(Claude conferiu em 11/12)*
- [ ] O "</> 2" dos servidores locais não aparece mais. Botão direito na barra →
      "Mostrar servidores locais (localhost)" traz de volta; desligue de novo.
- [ ] Clique no Wi-Fi → botão Bluetooth. Se o Windows deixar, ele desliga de verdade (fica cinza e
      continua cinza). Se o Windows bloquear, aparece "Bloqueado pelo Windows" e abre a página de Bluetooth
      das Configurações.
- [x] Do lado esquerdo da barra aparecem as IAs, o foco e o clima; à direita, a bandeja inteira (sem "Mais").
      Clique no clima e nas IAs: o painel abre alinhado à esquerda, embaixo do botão.
      Botão direito na barra → "Informações do lado esquerdo": tudo volta para a direita; ligue de novo. *(Claude conferiu em 11/12)*
- [ ] Painel das IAs: cada IA é **um bloco só**, com "Sessão (5 h)" e "Semana" dentro dele.
- [ ] Barra: cada IA é uma ficha só, com o ícone e `5h …% | sem …%`. Botão direito → "IAs na barra" escolhe 1, 2 ou 3.
- [ ] Cartão do ChatGPT: "Codex (5 h)", "Semanal" e "Chat". O botão "Ver no ChatGPT" abre a página de uso do ChatGPT
      (o uso do chat a OpenAI não passa para outros programas). Use o Codex: em até 3 min os números sobem.
- [ ] Ao abrir o Vitral, os números das IAs aparecem na barra em menos de 15 s (antes ficava só "IAs" por 1 min).
- [ ] Feche e abra a Vitral várias vezes seguidas: o Claude não some da barra (usa a última leitura guardada).
- [ ] Cartão "Antigravity": Modelos Gemini e Outros modelos (5 h e semana), e a linha "Chat do Gemini" com o botão
      "Ver no Gemini" (o Google não passa o uso do app do Gemini para outros programas). Na barra, uma ficha só.
- [ ] Gemini/Antigravity: depois de instalar o Antigravity CLI e entrar nele uma vez, o bloco do Gemini mostra os números
      (botão direito na barra → "Consultar o uso do Gemini/Antigravity na internet" precisa estar marcado).
- [ ] As IAs na barra e no painel mostram o ícone de cada uma (Codex, Claude, Gemini).
- [ ] Painel das IAs → "Conectar o Claude": abre o Claude Code numa janela preta. Espere carregar, feche,
      e em até 10 s o Claude aparece com os números. (Se pedir login, entre com a sua conta.)
- [ ] Botão direito na ilha → Formato: "Notch" vem primeiro e marcado; "Ilha flutuante (opcional)" é a outra.
- [x] Clique em "IAs": cartões com o selo de cada IA, a porcentagem e a barra. O alfinete fixa na barra, o X oculta. *(Claude conferiu em 11/12)*

## Ilha
- [ ] Notificações só na ilha: peça a alguém uma mensagem no WhatsApp (ou outro app). O balão do Windows
      não aparece; a ilha mostra o aviso. A mensagem continua na central de notificações (Win+A ou Win+N).
- [ ] Aperte as teclas de volume: só a ilha mostra o volume (o quadrinho do Windows não aparece).
- [ ] Configurações → Ilha → desligue "Só na ilha": o balão e o aviso de volume do Windows voltam.
- [ ] Botão direito na ilha → Posição: teste "No topo, à esquerda", "Na lateral direita" e volte para "No topo, no meio".
- [ ] Botão direito na ilha → Tema → "Abrir a pasta dos temas…": abre a pasta com "Pôr do sol.ini".
      Escolha o tema "Pôr do sol" e depois volte para o seu tema.

## Área de trabalho
- [ ] Configurações → Área de trabalho → Papel de parede animado › "Aurora". No notebook, tire da tomada:
      em até 5 s a Aurora para. Ponha na tomada: volta a se mexer.
      (Para não pausar, desligue "Pausar na bateria".)

## Aviso de atualização
- [ ] Na próxima versão instalada pela Loja ou pelo winget, a ilha mostra "Nova versão …".

## Pacote (opcional, precisa do Modo de desenvolvedor, que já está ligado)

```powershell
powershell -ExecutionPolicy Bypass -File "D:\Code\Software\Vitral\packaging\msix\montar.ps1"
```

```powershell
powershell -ExecutionPolicy Bypass -File "D:\Code\Software\Vitral\packaging\msix\instalar-teste.ps1"
```

## Firewall (celular)
Se aparecer o aviso do Firewall do Windows para o `vitral.exe`, marque **só "Redes privadas"** e
clique em **Permitir acesso**. Sem isso, o celular não acha o PC.

## Faixa de FPS em jogos
Para o FPS aparecer (e não "FPS sem permissão"), rode uma vez no PowerShell **como administrador**
e depois saia e entre de novo no Windows:

```powershell
Add-LocalGroupMember -SID "S-1-5-32-559" -Member $env:USERNAME
```

## Dock: botão de todos os apps e casinha da barra
- [ ] O dock está um pouco menor que antes (ícones médios: 44 em vez de 48).
- [ ] No meio dos fixados há um botão azul com 4 quadrados. Clicar abre a grade com todos os apps do PC,
      em ordem alfabética, com ícone e nome. Clicar num app abre o app e fecha a grade. Esc fecha.
- [ ] Na grade, digitar filtra (ex.: "cla" mostra o Claude). Rodinha do mouse e setas andam pela grade.
- [ ] Botão direito num app da grade: "Fixar no topo da grade" (ele passa a ser o primeiro, com um alfinete)
      e "Fixar no dock" (ele aparece no fim dos fixados do dock). Fechar e abrir a Vitral mantém os dois.
- [ ] O botão de apps pode ser arrastado para outro lugar do dock e fica lá; arrastar para fora não o remove.
- [ ] Casinha da barra de cima: 1º clique minimiza todas as janelas e mostra a área de trabalho;
      2º clique traz todas de volta, a que estava na frente continua na frente.

## App do Google fixo
- [ ] Ligado por padrão. Botão direito no dock → "App do Google no centro da tela" marcado; o mesmo em Configurações → Dock.
- [ ] Sem o app do Google instalado, a opção vira "Instalar o app do Google…" e abre a página oficial de download.
- [ ] A janela do app do Google fica no centro exato da tela, na altura escolhida (topo em `google_topo` no config.ini).
- [ ] Arrastar a janela para outro lugar: ao soltar, ela volta para o centro.
- [ ] Apertar o X do app: em menos de 1 s ele reaparece na tela inicial, no mesmo lugar.
- [ ] Desmarcar a opção: o X volta a mandar o app para a bandeja.

## Engrenagem na barra de cima
- [ ] À esquerda da casinha há uma engrenagem. Clicar abre as Configurações do Vitral; parar o mouse mostra a dica.

## Configurações no vidro
- [ ] Engrenagem da barra abre as Configurações em vidro, no meio da tela do mouse; dá para arrastar pelo alto da janela.
- [ ] Páginas com ícones à esquerda; opções em cartões; liga/desliga vira chave; o resto mostra o valor numa etiqueta.
- [ ] Páginas Ilha e Dock rolam com a rodinha e mostram a última opção (Esconder a barra do Windows).
- [ ] Teclado: setas escolhem, Tab troca de lado, Enter muda, Ctrl+Tab troca de página, Esc fecha.
- [ ] Fechar (X ou Esc) e abrir de novo: a memória volta ao que era antes de abrir.

## Idiomas novos (francês, italiano, russo, japonês)
- [ ] Configurações → Geral → Idioma: abre uma lista de vidro com "Do Windows (automático)" e os 8 idiomas; o escolhido fica marcado.
- [ ] Escolher Français, Italiano, Русский e 日本語: dock, barra, ilha, menus e datas mudam na hora.
- [ ] Instalação nova (sem "idioma" no config.ini): abre no idioma do Windows; Windows num idioma que o Vitral não tem abre em inglês.
- [ ] Testar sem mudar a configuração: `target\release\vitral.exe --idioma ja`.

## Clima ao lado da data e hora
- [ ] O ícone do clima fica colado na data e hora, na mesma cápsula da barra.
- [ ] Clicar no clima abre um painel só de clima: agora, máxima/mínima, chance de chuva e os próximos dias.
- [ ] Engrenagem do painel: troca a cidade e liga/desliga o clima, sem mexer no link da agenda.
- [ ] Clicar na data e hora abre o calendário e a agenda, sem o clima repetido.

## Minimizar e restaurar pelo dock
- [ ] Minimizar uma janela: ela voa até o ícone dela no dock, uma imagem só (sem uma segunda cópia atrasada).
- [ ] Restaurar (clique no ícone): a janela volta do ícone, sem nada voando no sentido contrário.
- [ ] Durante a animação os ícones do dock não encolhem e crescem de novo.
- [ ] Sair da tela cheia várias vezes seguidas: o Vitral não fecha sozinho.

## Conversor de arquivos (roda)

1. Na área de trabalho, clique uma vez numa foto e aperte **Ctrl+Alt+C**. A roda abre em volta do ícone.
2. Passe o mouse nas fatias: o centro diz o formato e para que serve. Clique em **PNG**: aparece "Pronto" e o arquivo novo surge ao lado do original (nunca substitui nada; repete vira "nome (2)").
3. Clique no centro ("Clique para mostrar"): a pasta abre com o arquivo selecionado.
4. Numa pasta do Explorer, selecione 2 fotos e aperte Ctrl+Alt+C → escolha **PDF**: sai um PDF com uma página por foto.
5. Botão direito num arquivo → **Converter com o Vitral** (no Windows 11: "Mostrar mais opções"). Com vários arquivos selecionados, todos entram na mesma roda.
6. Arraste um arquivo até a ilha e solte: a roda abre embaixo dela; a fatia **Guardar** manda para a prateleira, como antes.
7. Teclado: setas escolhem, Enter converte, 1–9 escolhem direto, Esc fecha. Clicar fora fecha.
8. Um MP3/WAV → FLAC ou M4A; um ZIP → **Extrair** ou 7Z; uma pasta → ZIP.
9. Configurações → Atalhos → **Conversor de arquivos** desligado: Ctrl+Alt+C não faz nada, o item some do botão direito e soltar na ilha volta a só guardar na prateleira.

## Vigia durante atividade contínua

- [ ] Mantenha o dock, a ilha ou um painel animando por mais de 20 segundos. Continue interagindo com a interface e confirme que o processo permanece aberto com o mesmo PID.
- [ ] Mantenha um menu aberto por mais de 20 segundos. Feche o menu e confirme que a interface continua respondendo e que o processo não reiniciou.
- [ ] Mantenha abertos por mais de 20 segundos, separadamente, o relatório de Consumo, o diálogo de Exportar configurações e um menu nativo do Windows. Continue interagindo com o diálogo disponível. Ao fechar cada um, confirme que o Vitral mantém o PID e que não registrou travamento.
- [ ] Na sessão de testes, inicie uma instância limpa com `VITRAL_TESTE=interface`. Após a pausa induzida, confira em `vitral.log` a etapa registrada e o reinício. Deve ficar somente uma instância do Vitral.
- [ ] Repita com a barra original substituída e confira que ela volta se o Vitral não retornar. Teste também Ctrl+Alt+Shift+F12 e verifique todas as telas.
- [ ] Suspenda o computador por pelo menos 30 segundos com o Vitral ativo. Ao retornar, confira que o Vitral continua com o mesmo PID e que a suspensão não gerou aviso de travamento.
- [ ] Em sessão de testes, deixe o vigia adotar o Vitral após um reinício. Induza um travamento na segunda instância antes da primeira sondagem bem-sucedida e confirme que o vigia reage à nova instância.

## Configurações → Geral → Consumo

- [ ] Abra **Consumo**. Confira versão do Vitral e do Windows, RAM privada, CPU, tempo até o primeiro quadro e número de monitores.
- [ ] Compare o relatório com o vidro ao vivo ligado e desligado. O modo de captura deve mudar para **Vidro estático** quando a captura estiver inativa.
- [ ] Troque o idioma e confira os rótulos do relatório. A RAM privada aparece separada das estimativas por componente.

## Fila de avisos da ilha

- [ ] Dispare dois lembretes com poucos segundos de diferença. O segundo aparece ao terminar o primeiro, mesmo quando os avisos têm o mesmo tamanho.
- [ ] Durante um lembrete, ajuste o volume duas vezes. O valor mais recente aparece imediatamente e o lembrete volta após o aviso de volume.
- [ ] Dispare mais de quatro avisos enquanto um já está na tela. A ilha mantém até quatro pendentes e volta ao estado compacto ou ocioso quando terminarem.

## Restauração da barra ao reiniciar

- [ ] Numa sessão de testes, provoque um reinício com a substituição da barra ligada. Confirme que a barra do Explorer volta antes de a nova instância assumir e que fica somente um Vitral aberto.
- [ ] Repita com as opções originais do Explorer de ocultar automaticamente ligadas e desligadas. Após sair do Vitral, confira que voltou ao valor original em todos os monitores.
- [ ] Simule falha ao gravar reinicio.txt, falha ao iniciar a nova instância e falha na resposta do Explorer. Em cada situação, o Vitral reiniciado deve manter a barra do Explorer à mostra e nunca assumir a substituição sem confirmação da restauração.
- [ ] Aperte Ctrl+Alt+Shift+F12 durante a troca de instância. A barra do Explorer deve continuar visível.

## Conversão em segundo plano na ilha

- [ ] Inicie uma conversão longa e feche a roda com Esc. A ilha mostra o formato e o progresso, ou um anel estático quando o conversor não informa porcentagem.
- [ ] Inicie uma segunda conversão enquanto a primeira continua. Feche a roda. Ao terminar a mais nova, confirme que a ilha volta a mostrar a primeira se ela ainda estiver em andamento.
- [ ] Repita com música tocando e com um temporizador ativo. O indicador de conversão deve caber na pílula compacta sem substituir essas atividades.
- [ ] Feche a roda no momento em que uma conversão rápida termina. A ilha mostra o resultado e não volta a exibir uma atividade já encerrada.

## Cancelamento de conversões de texto

- [ ] Selecione vários arquivos de texto grandes, converta para RTF e clique em **Cancelar** no centro da roda. Repita ativando com Enter.
- [ ] Confirme que os originais e resultados já concluídos continuam intactos. A conversão não deixa um arquivo de saída incompleto nem um temporário após cancelar.
- [ ] Repita com RTF, DOCX ou ODT para TXT. Teste com um TXT de mesmo nome no destino. O arquivo existente deve permanecer intacto.
- [ ] Pressione Esc durante a conversão. A roda fecha e a tarefa continua em segundo plano.

## Cancelamento de áudio e vídeo

- [ ] Inicie um WAV para MP3 e um MP4 para WMV com arquivos longos. Na roda, use **Cancelar** durante a conversão e verifique que o original permanece intacto.
- [ ] Se o driver demorar para liberar o temporário, aguarde a limpeza em segundo plano. A versão final não deve aparecer para uma conversão cancelada.
- [ ] Converta até o fim e repita com um arquivo de mesmo nome já no destino. Preserve o existente e abra normalmente o novo arquivo com sufixo.

## Ilha 2.0: várias atividades ao mesmo tempo

- [ ] Com música tocando, comece um download grande no Chrome, Edge ou Firefox. A pílula mostra a música e, ao lado, uma etiqueta com o download (MB baixados). Passe o mouse: a ilha aberta mostra uma linha com o nome do arquivo, o tamanho e a velocidade.
- [ ] Copie uma pasta grande no Explorer. Aparece "Copiando arquivos" com a porcentagem e uma barra fina. Ao terminar, a linha some sozinha.
- [ ] Abra um instalador comum (Inno Setup, MSI ou NSIS). Durante a instalação, a ilha mostra o nome do instalador e a porcentagem.
- [ ] Na ilha aberta sem música, clique no botão do cronômetro (ao lado de "Temporizador") três vezes. Aparecem três cronômetros contando juntos. O × de cada linha fecha só aquele cronômetro.
- [ ] Com duas ou mais atividades, segure Shift e gire a rodinha sobre a ilha. A atividade da frente muda. Sem Shift, a rodinha continua mudando o volume.
- [ ] Clique com o botão do meio na pílula. A atividade da frente fica fixada (ícone de alfinete na ilha aberta). Clique de novo para soltar. Clicar numa linha da ilha aberta também fixa ou solta.
- [ ] Em Preferências > Ilha, troque "Prioridade das atividades" entre Música, Progresso e Tempo e confira a ordem na pílula.
- [ ] Desligue "Atividades na ilha". Downloads e cópias deixam de aparecer; cronômetros e temporizador continuam.
- [ ] Aperte Caps Lock. Aparece o aviso e um ícone de teclado fica na pílula enquanto estiver ligado. Num Lock mostra só o aviso.
- [ ] Conecte um pendrive. A ilha mostra o nome e a letra; clique para abrir a unidade. Ao remover, aparece "Removido".
- [ ] Com um compromisso na agenda (link ICS) começando em até 15 minutos, a ilha mostra o título e "Em N min".
- [ ] Com um fone ou mouse Bluetooth com 15% ou menos de bateria, aparece um aviso uma única vez (volta a avisar só depois de carregar).

## Vitral Flow: automações (Quando → Se → Então)

- [ ] Abra Preferências > Vitral Flow. Aparecem as 9 receitas prontas, todas desligadas.
- [ ] Ligue a chave de "Abrir um jogo → Ativar o modo jogo + Silenciar notificações". Abra um jogo em tela cheia: nenhuma notificação aparece na ilha; ao sair do jogo, elas voltam.
- [ ] Ligue "Conectar um fone ou caixa de som → Trocar a saída de áudio". Conecte o fone Bluetooth: o som passa para ele sozinho.
- [ ] Ligue "Conectar um monitor → Restaurar a organização das janelas". Arrume as janelas com os 3 monitores, desconecte um, depois reconecte: em uns 3 segundos as janelas voltam ao lugar.
- [ ] Clique numa receita (fora da chave) para abrir o editor. Troque o "Quando" para "Chegar a um horário" e escolha um horário daqui a 1 minuto. No horário, a ação acontece.
- [ ] No editor, escolha "Emitir um aviso personalizado", escreva um texto e aperte Enter. "Testar agora" mostra o aviso na ilha com um som.
- [ ] Ligue "Baixar uma imagem → Oferecer conversão e organização". Baixe uma foto no navegador: a ilha oferece "Converter" e "Organizar". "Organizar" move para Imagens\Baixadas\AAAA-MM.
- [ ] Ligue "Terminar uma conversão → Mostrar o resultado na ilha". Converta um arquivo: a ilha mostra o arquivo pronto; clique para abrir a pasta.
- [ ] Ligue "Iniciar uma reunião → Ativar o modo privacidade". Com a câmera ou o microfone em uso, as notificações aparecem sem o conteúdo e o que você copia não vai para o histórico.
- [ ] Ligue "Bateria ficar baixa → Ativar a economia de recursos" (mude o nível para um valor acima da bateria atual para testar). Fora da tomada, o vidro fica fixo e o papel de parede animado para; ao ligar o carregador, tudo volta.
- [ ] "Nova automação" cria uma regra; "Apagar automação" remove; "Restaurar as receitas prontas" traz de volta as que faltam.
- [ ] Desligue a chave "Vitral Flow": nenhuma automação dispara.

## Vitral Command (Alt+Espaço)
1. Digite `brilho 40`, `volume 25`, `timer 15`, `foco 50`, `tema escuro` e aperte Enter em cada um: a ação acontece e a ilha avisa.
2. Digite `cor #C8A96B`: aparecem HEX, RGB e HSL; Enter copia.
3. Com uma janela aberta, digite `monitor 2`: a janela vai para o outro monitor.
4. Selecione um texto, abra a busca e digite `traduzir`: abre a tradução.
5. `topo`, `transparencia 70`, `acordado 30`, `desligar em 60` (depois `cancelar desligamento`), `qr olá`, `hora tokyo`, `1920x1080 1280`.

## Central de áudio
1. Barra superior › Som: a lista "Entrada" mostra os microfones; clicar troca o padrão.
2. Clique com o botão direito em "+ Guardar 1": guarda o som de agora. Mude volumes e clique no perfil: volta tudo.
3. Mude um volume e clique em "Restaurar": volta como estava ao abrir o painel.
4. Passe o mouse sobre a barra de volume de um app e gire a rodinha.

## Área de transferência 2.0
1. Copie alguns textos. Na busca, digite `#trabalho`, escolha uma cópia e aperte Ctrl+P: ela fica na coleção (aparece "· #trabalho").
2. Digite `links`, `codigos`, `erros`, `fixados`: só aparece esse tipo.
3. Copie "olá mundo" e digite `maiusculas`: Enter cola "OLÁ MUNDO" na janela de antes.
4. Copie um texto com links, cores (#fff) e e-mails; digite `links`, `cores`, `emails`.
5. Selecione arquivos no Explorer, abra a busca e digite `caminho`.
6. Digite `privado 5`: copie algo e veja que não entra no histórico. `privado sair` volta ao normal.
7. Numa cópia, aperte Ctrl+I: o app que copiou passa a ser ignorado (Configurações › Área de transferência › Apps ignorados mostra quantos; clique limpa).
8. Configurações › Área de transferência › Apagar cópias antigas: escolha "Depois de 1 hora".

## Captura
1. Na busca, digite `print 3` e Enter: depois de 3 segundos abre o recorte do Windows.
2. Recorte uma área com texto. Na busca, digite `ocr`: o texto vai para a área de transferência (Ctrl+V cola).
3. Digite `fixar print`: o print fica flutuando por cima das janelas. Arraste, gire a rodinha, Ctrl+C copia; clique duplo, botão direito ou Esc fecham.
4. Na busca, escreva `print`, escolha uma imagem copiada e aperte Ctrl+P (fixa) ou Ctrl+T (copia o texto).

## Central de saúde
1. Configurações › Diagnóstico › Central de saúde: mostra RAM, CPU, histórico (depois de 5 min), aberturas e erros.
2. Configurações › Diagnóstico › Configurações anteriores: no primeiro dia avisa que não há cópia diferente; a partir do segundo dia volta para a de ontem.

## Organização da área de trabalho
Antes: seus ícones estão escondidos pelo Windows hoje (botão direito na área de trabalho › Exibir › Mostrar ícones). Para testar, ligue-os ali.
1. Na busca do Vitral, digite `organizar area de trabalho` e Enter. Os ícones vão para colunas por tipo, com um painel de vidro e título atrás de cada grupo.
   - Se aparecer o aviso sobre "Organizar ícones automaticamente", desligue essa opção no menu Exibir e repita.
2. Digite `voltar icones`: cada ícone volta para onde estava e os painéis somem.
3. Digite `esconder icones` e depois `mostrar icones`.
4. Configurações › Área de trabalho › "Clique duplo esconde os ícones": ligue, dê dois cliques num espaço vazio da área de trabalho (esconde) e de novo (mostra). Dois cliques em cima de um ícone continuam abrindo o arquivo.
5. Com os ícones arrumados do seu jeito, digite `guardar icones`. Desconecte um monitor e conecte de novo: uns 4 s depois, os ícones voltam ao lugar.

## Múltiplos monitores
1. Busca: `brilho 2 70`. Só o monitor 2 muda (monitores externos precisam aceitar DDC/CI; alguns DisplayLink não aceitam).
2. Botão direito na ilha › Monitor › "Seguir o mouse". Leve o mouse para outro monitor: em até 2 s a ilha vai junto.
3. Escolha um monitor para a ilha e outro para o dock. Desconecte e reconecte um monitor: uns 4 s depois, os dois voltam para onde estavam nessa combinação.
4. Busca: `papel de parede monitor 2` → escolha uma imagem: só o monitor 2 muda.
5. Busca: `papel de parede panoramico` → escolha uma imagem larga: ela atravessa os três monitores.

## Temas novos
1. Botão direito na ilha › Tema: aparecem Crystal Clear, Midnight, Graphite, Frost, Aurora, Obsidian, Minimal e OLED Black. Clique em cada um e veja dock, barra e ilha mudarem na hora.
2. Na busca: `tema oled` e Enter.
3. Configurações › Temas: o botão passa pelos temas novos também.

## Conta-gotas e lupa
1. Busca: `conta-gotas` e Enter. Clique em qualquer cor da tela: aparece a cor (ex.: #4A8FFF) e ela fica copiada. O clique não aperta nada embaixo. Botão direito cancela.
2. Busca: `lupa`: abre a Lupa do Windows (Windows + Esc fecha).

## Editor visual
1. Configurações › Vidro e efeitos. Clique em Refração, Transparência, Borda, Reflexos, Granulação, Sombras e Cantos: o dock, a barra e a ilha mudam na hora.
2. Velocidade das animações e Elasticidade: abra a busca ou passe o mouse no dock para ver a diferença.
3. "Voltar ao padrão" desfaz tudo.

## Ferramentas de arquivos
1. Abra uma pasta de teste no Explorer, selecione 3 arquivos, abra a busca (Alt+Espaço) e digite `renomear Teste #`: viram Teste 1, Teste 2, Teste 3. Depois `renomear desfazer`.
2. Com a pasta aberta, digite `duplicados`: um aviso aparece e, no fim, abre um relatório no Bloco de Notas.
3. `espaço`: relatório do que mais ocupa espaço na pasta.
4. `favoritar` com a pasta aberta; depois `fav` lista as favoritas. `recentes` lista os últimos arquivos abertos.
5. `internet` mostra a conexão. Em Configurações › Ferramentas, ligue "Avisar quando a internet cair" e desligue o Wi-Fi do celular-roteador para ver o aviso (opcional).

## Pequenas ferramentas
1. Busca: `nota flutuante Comprar pão`. A nota aparece por cima; escreva, arraste pela faixa de cima, mude o tamanho pela borda. Feche e abra o Vitral: ela volta. O ✕ apaga (fica em `%APPDATA%\Vitral\notas_flutuantes\apagadas`).
2. Busca: `régua`. Arraste, aperte R para girar, rodinha muda o tamanho, passe o mouse para ver os pixels. Esc fecha.
3. Busca: `modo leitura`. Tudo em volta da janela da frente escurece; troque de janela e o escuro acompanha. De novo desliga.
4. Configurações › Ferramentas › Expansor de texto: ligue. No Bloco de Notas digite `;obg` e `;data`. "Editar abreviações" abre a lista.
5. Clique no relógio da barra e na seta do topo do calendário: ele fica largo, com os próximos 14 dias. A seta de novo volta ao normal.

## Celular (extras)
1. Ligue o celular (Configurações › Celular) e abra a página pelo QR Code. Na janela do QR aparece "Aparelhos conectados" com o nome do celular.
2. No PC, busca: `celular Oi do PC`. Em até 3 s aparece na aba Texto do celular, com botão Copiar. Com um link, o botão é Abrir.
3. No celular, aba Texto › "Abrir no navegador do PC" com um endereço: abre no PC e a ilha avisa.
4. "Pegar do PC": o PC pergunta se pode. Sim vale 10 minutos; Não, o celular mostra que não foi permitido.
5. Mande uma foto: vai para Imagens › Vitral (celular). Um vídeo grande mostra o progresso na ilha.

## Central de saúde (extras)
1. Use o PC uns minutos e abra Configurações › Diagnóstico › Central de saúde: aparece "Tempo de desenho por parte" com ilha, dock e barra.
2. Configurações › Diagnóstico › Reiniciar uma parte › Dock: o dock some e volta em 1 s; a ilha e a barra continuam.

## Captura (extras)
1. Busca: `gravar tela`. A tela escurece; arraste uma área. Aparece borda vermelha e o botão "Parar". Mexa em algo por 5 s e clique em Parar: a pasta Vídeos › Vitral abre com o MP4 selecionado. Ele toca normal?
2. Busca: `gif`, clique uma vez sem arrastar (grava a tela toda), pare depois de 5 s. O GIF repete sozinho? A borda e o botão NÃO aparecem no arquivo?
3. Faça um print (busca `print`) e depois busca `anotar`. Teste: seta, caixa, marca-texto, desfocar, tarja e número; Ctrl+Z desfaz; "Copiar" e cole no Paint/WhatsApp; "Salvar" (vai para Imagens › Vitral).
4. No editor, aperte e segure "Arrastar" e solte num chat ou numa pasta: chega um PNG.
5. `fixar print`: com Ctrl apertado, arraste a imagem para uma pasta. Aperte E na imagem fixada: abre o editor.

## Área de trabalho (extras)
(Precisa dos ícones à mostra: `mostrar ícones` na busca.)
1. `organizar área de trabalho` e depois `editar grupos`: arraste um grupo e puxe uma borda. Os ícones de dentro foram junto? Esc termina e o vidro volta no lugar novo.
2. `regras` (liga). Salve um PDF qualquer na área de trabalho: em ~2 s ele vai para o grupo Documentos. Crie um "Novo documento de texto" e demore para digitar o nome: ele só mexe depois que você terminar.
3. `área temporária`: abre a pasta "Temporário (Vitral)" na área de trabalho.
4. `grupo virtual Trabalho`: aparece um painel. Arraste 2 programas do Menu Iniciar ou do Explorer para dentro. Clique abre. Windows + D: o painel continua. Botão direito › Apagar este grupo.
6. Busca `print` › "Capturar e anotar": clique numa janela (sai só ela, sem sombra), depois de novo arrastando uma área, depois apertando T (tela toda). Abre o editor e já fica copiado.

## Monitores: janelas no lugar
1. Com o Vitral aberto há 5 min ou mais, deixe janelas no monitor de 1280×720. Desconecte esse monitor e conecte de novo: em ~4 s as janelas voltam para ele.

## Configurações reorganizadas
1. Abra as Configurações. À esquerda: Visão geral e as seções APARÊNCIA, PRODUTIVIDADE, INTEGRAÇÕES e SISTEMA. A rodinha do mouse sobre a lista rola as páginas.
2. Visão geral: aparece a memória de agora, o que está ligado e a legenda das etiquetas de consumo.
3. Dock: a prévia no alto mostra o dock. Troque "Tamanho dos ícones" e "Posição do dock": a prévia muda junto.
4. Ilha dinâmica: troque "Tamanho" e "Formato": a ilha da prévia muda.
5. Digite `bateria` (sem clicar em nada): aparecem os resultados. Digite `area temporaria` sem acento: acha. Esc limpa a busca.
6. Mude 2 opções (por exemplo Contraste e Movimento). Aparece o botão "Desfazer" no alto: clique duas vezes (ou Ctrl+Z) e as duas voltam como estavam.
7. Troque o idioma para English e volte: os nomes das páginas e das seções mudam junto.
8. Automações › Nova automação: o editor abre na mesma página, como antes.

## Instalador (`dist\Instalar Vitral.exe`)
1. Abra o `Instalar Vitral.exe`. Aparece o cartão de vidro com luzes coloridas se mexendo devagar, o ícone balançando e os itens entrando um depois do outro. Passe o mouse no botão: ele cresce e o brilho do vidro segue o mouse.
2. Clique nas duas chaves (Abrir com o Windows / Atalho na área de trabalho): a bolinha desliza. Arraste o cartão pelo fundo: a janela anda.
3. Clique em "Atualizar" (ou "Instalar"). O Vitral aberto fecha sozinho, a barra enche com um brilho correndo e aparece "Tudo pronto!" com o selo verde. "Abrir o Vitral" abre a versão instalada.
4. Menu Iniciar: digite Vitral. O atalho abre o Vitral de `%LOCALAPPDATA%\Programs\Vitral`.
5. Configurações do Windows › Aplicativos: o Vitral está na lista. Clique em Desinstalar: abre a tela de desinstalação (botão rosa). Desinstale: a barra do Windows volta e o atalho some. Suas configurações ficam (a não ser que você ligue "Apagar também minhas configurações").

## Lembretes que repetem, chamada, faixa de jogo e widgets (dez/2026)
1. Na barra, crie o lembrete "Remédio todo dia 8h": a dica diz "aviso ... e depois todo dia". No painel, o botão de repetir fica colorido; clique nele para trocar (Não repete → Todo dia → Dias úteis → Toda semana).
2. Quando um lembrete tocar, a ilha mostra "Adiar 10 min" e "Feito". "Adiar" faz ele voltar em 10 minutos.
3. Entre numa chamada (Discord, Teams, WhatsApp): depois de 10 s com o microfone em uso, a ilha mostra "Chamada · app" com o tempo correndo.
4. Faixa de jogo: agora mostra também a temperatura da placa de vídeo e o uso de memória.
5. Configurações → Aparência → **Widgets**: ligue/desligue cada widget (relógio, data, clima, relógio mundial, lembrete, tarefas, temporizador, baterias, sistema, música, foto). Escolha as cidades e a pasta das fotos. A camada muda de tamanho conforme o que está ligado.

## Barra do Windows sempre escondida (24/12/2026)
1. Abra o Vitral: a barra do Windows some nos três monitores. Leve o mouse até embaixo: ela não aparece.
2. Botão direito no dock › Desligar o dock: a barra do Windows aparece. Ligue o dock de novo pela ilha: ela some sozinha.
3. Reinicie o PC: depois de alguns segundos ela está escondida.

## Explorador, papel de parede animado, cópia completa (dez/2026)
1. Ctrl+Alt+E: abre o explorador do Vitral. Entre numa pasta, volte com o botão lateral do mouse, abra uma aba (Ctrl+T) e troque entre lista e grade.
2. Numa pasta de teste: crie uma pasta, renomeie (F2), copie e cole, apague (Del) e desfaça (Ctrl+Z: o arquivo volta da Lixeira). Segure Ctrl+V: cola uma vez só. Arraste um arquivo para outra pasta e depois para a Lixeira da lateral.
3. Botão direito num arquivo: o menu entra e sai com animação. "Mostrar no Explorador do Windows" abre a pasta no do Windows.
4. Configurações › Área de trabalho › Papel de parede animado: experimente as 5 cenas e um vídeo seu. Os ícones continuam na frente? Cubra a tela com uma janela: ele pausa. "Do Windows (parado)" desliga.
5. Configurações: troque de página, role e ligue uma chave. Tudo desliza sem tranco?
6. Mini player: arraste a barrinha da música.
7. Configurações › Diagnóstico › Exportar tudo: guarde o arquivo num lugar só seu (ele leva notas, tarefas e o link da agenda).
8. Copie uma pasta grande de teste e, com a janela de progresso aberta, feche o Vitral pelo menu: a cópia continua até o fim.
9. Suspenda o PC e volte: dock, barra e ilha aparecem normais. Desligue e ligue um monitor: idem.

## Gênio, dock por monitor, vidro leve e página Conheça (dez/2026)
1. Configurações › **Conheça**: clique em "Mostrar" em cada linha. Cada uma demonstra o recurso e não muda nada.
2. Minimize uma janela clicando no ícone dela no dock: ela escorre até o ícone sem tranco? Clique de novo: ela volta. Clique **no meio** do caminho: ela inverte. Teste com o Chrome, um vídeo tocando e uma janela maximizada.
3. Minimize pelo botão da própria janela: usa a animação do Windows, como antes.
4. Configurações › Dock › **Um dock em cada monitor**: aparecem nos 3 monitores. No dock do 2º, botão direito › mude o tamanho e a borda: só ele muda. Fixe um app em um: aparece nos outros.
5. Com os 3 docks, desconecte e conecte um monitor: nenhum dock duplica nem some. "Desligar o dock neste monitor" apaga só aquele.
6. Abra um vídeo em tela cheia em um monitor: só o dock dele some.
7. Configurações › Vidro e efeitos › Motor do vidro › **Leve**: o fundo aparece desfocado atrás do dock, da barra e dos painéis? As bordas ficam limpas? Volte para "Com refração".
8. **Ctrl+Alt+J**: todas as janelas aparecem com miniatura ao vivo. Clique numa, use as setas + Enter, feche uma pelo X, troque de área de trabalho e crie uma no "+". Esc volta. O dock não pode se mexer.
9. **Ctrl+Alt+Shift+I** (esconde a ilha) e mude o volume: o aviso aparece em cima do dock. O mesmo atalho traz a ilha.
10. Neve no dock: ela se acumula e o mouse a varre? Abra um jogo: ela para.
11. Selecione uma foto grande no Explorer, Ctrl+Alt+C › Reduzir › 500 KB: o arquivo novo tem até 500 KB.
12. Com música tocando e o mouse na ilha aberta: ← e → trocam de música (antes abriam a Central de controle e o Explorador). Depois, Ctrl+Alt+E e Ctrl+Alt+Shift+C continuam funcionando.
13. Medir: `powershell -ExecutionPolicy Bypass -File scripts\medir.ps1 -Processo vitral -Minutos 10`, uma vez com um dock, uma com os 3 docks e uma com o vidro Leve.

## Versão 0.11.0: jogos, widgets, explorador e reuniões (28/12/2026)
1. **Jogo:** abra um jogo em tela cheia pelo dock e jogue 5 minutos. Ele não pode minimizar sozinho. Saia com Alt+Tab e volte pelo dock: ele volta uma vez só, sem piscar. Dock, barra e ilha somem no monitor dele.
2. Se algum jogo não for reconhecido: Configurações › Aplicativos › **Meus jogos** › Colocar.
3. **Widgets:** Configurações › Widgets › **Arrumar os widgets**. Arraste, encoste nas bordas e em outro widget, mude tamanho e estilo. Feche e abra o Vitral: ficaram no lugar?
4. **Explorador** (Ctrl+Alt+E): Ctrl+D abre dois lados; arraste um arquivo de teste de um para o outro. Alt+P mostra a prévia. Entre num ZIP e extraia com Ctrl+E.
5. **Dock:** segure um ícone em cima de outro para juntar os dois; botão direito desfaz. Receba uma notificação: o número aparece no ícone e some ao abrir o app.
6. **Música:** abra a ilha com a letra e clique numa linha: a música vai até ela. Pare o mouse no player no dock: os botões da prévia funcionam?
7. **Reunião:** crie um compromisso com link do Meet para daqui a 2 minutos. A ilha oferece Entrar perto da hora (a agenda por link pode demorar até 30 min para atualizar; o calendário também mostra o botão).
8. **Canto da tela:** Configurações › Área de trabalho › Clique no canto. Escolha um canto e clique nele: as janelas daquele monitor somem; outro clique as traz.
9. **Claude Code:** Configurações › Inteligência artificial › **Permitir ou negar pela ilha**. Peça algo que precise de permissão e responda pela ilha.

## Versão 0.11.1: menu dos ícones em segundo plano (29/12/2026)
1. Botão direito no qBittorrent e no Google Drive, na barra: o menu de cada um abre, e a opção de sair funciona.
2. Clique esquerdo neles: abre a janela, como na barra do Windows.
3. Repita com outros ícones dali (Lark, spacedesk, Chrome): continuam funcionando.

## Versão 0.12.0: visualizador de fotos (30/12/2026)
1. **Virar o padrão:** Configurações › Ferramentas › **Abrir as fotos com o Vitral**. Na tela do Windows, escolha o Vitral. Abra uma foto com dois cliques. Para voltar ao ImageGlass, escolha-o na mesma tela.
2. **Ver:** roda do mouse amplia onde o mouse está; arraste para passear; setas passam; F11 tela cheia; F5 apresentação.
3. **Editar:** tecla E. Corte, mexa na luz, desenhe uma seta e use **Salvar cópia**. A foto original ficou igual?
4. **Girar e Salvar na foto:** use uma cópia de teste, e depois **Desfazer**.
5. **Comparar:** no explorador do Vitral, escolha duas fotos, botão direito › **Comparar no Vitral**.
6. **Imprimir** (Ctrl+P) e **usar como papel de parede**: confira o resultado.
7. **Fotos suas:** uma foto do celular (HEIC, se tiver), uma da câmera (RAW) e um PSD.

## Instalador: escolher a pasta (31/12/2026)
1. Abra o `Instalar Vitral.exe` e clique em **Configuração avançada**. Aparece a pasta de hoje.
2. **Alterar…** › escolha uma pasta sua (por exemplo, no D:). O instalador cria uma pasta `Vitral` dentro dela e avisa que o Vitral sai da antiga.
3. Escolha `C:\Windows`: ele recusa com um aviso, e a pasta boa continua escolhida.
4. **Atualizar**: o Vitral abre da pasta nova, os atalhos e o início com o Windows continuam funcionando, e as configurações são as mesmas.
5. Para voltar: abra o instalador de novo › Configuração avançada › **Usar a pasta padrão** › Atualizar.

## Win+D, atalho do assistente e ilha com música (31/12/2026)
1. **Win+D:** com janelas abertas nos três monitores, aperte Win+D: todas minimizam. De novo: voltam, com a mesma na frente. O menu Iniciar não pode abrir. Segure as teclas: não pisca.
2. Desligue o dock (a barra do Windows volta): Win+D continua funcionando, agora pelo Windows.
3. **Ctrl+Win+D** ainda cria uma área de trabalho nova.
4. **Assistente:** Configurações › Atalhos mostra o atalho que está valendo (Ctrl+Alt+Espaço). Aperte: o assistente abre.
5. **Ilha:** Configurações › Ilha dinâmica › **Encolher com música** › Depois de 5 s. Toque uma música: em 5 segundos ela vira uma linha. Troque de música: ela volta por 5 segundos. Pare o mouse na linha: ela abre.
6. Com ela encolhida, mude o volume: o aviso aparece e depois ela volta a ser linha.

## Visualizador em monitor estreito (01/01/2027)
1. Num monitor em pé, com a escala do Windows em 200% ou mais, abra uma foto: a janela aparece inteira na tela.
2. Encolha a janela ao mínimo e abra **Editar**: a barra de baixo não cobre o botão **Fechar**.
3. Aumente a foto e arraste até os cantos; depois, em **Cortar**, arraste o corte inteiro até as bordas: nada fecha sozinho.
