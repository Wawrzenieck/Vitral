# Vitral 2 — mapa das novas funções (pedido de 12/12/2026)

Legenda: ✅ pronto · 🟡 parte pronta · ⏳ a fazer · ⚠️ limite do Windows (com alternativa)

## 7. Central de áudio avançada
| Função | Estado | Onde |
|---|---|---|
| Volume por app, silenciar um app | ✅ (já existia) | Barra superior › Som |
| Troca rápida de saída (caixa/fone) | ✅ (já existia) | Som › Saída |
| Troca rápida de entrada (microfone) | ✅ novo | Som › Entrada |
| Perfis de áudio | ✅ novo (3 perfis) | Som › Perfis (botão direito guarda) |
| Rodinha do mouse nos volumes | ✅ novo | Sobre qualquer barra de volume do painel |
| Indicador de microfone em uso | ✅ (já existia) | Ilha |
| Restaurar volumes anteriores | ✅ novo | Som › Restaurar |

## 8. Captura de tela
| Função | Estado |
|---|---|
| Região / janela / tela | ✅ `print` › "Capturar e anotar": arraste a área, clique numa janela ou T para a tela inteira; copia e abre no editor. O Recorte do Windows continua como opção |
| Captura atrasada | ✅ `print 5` na busca |
| Gravação de tela e GIF | ✅ `gravar tela` (MP4) ou `gif` na busca: escolhe a área, botão Parar, vai para Vídeos › Vitral |
| OCR (copiar texto da imagem) | ✅ `ocr` na busca ou Ctrl+T numa imagem copiada |
| Setas, marcações, desfoque, esconder dados | ✅ `anotar` na busca ou E numa captura fixada: seta, caixa, marca-texto, desfocar, tarja, números |
| Histórico de capturas | ✅ prints copiados entram no histórico da busca |
| Fixar flutuando | ✅ `fixar print` ou Ctrl+P numa imagem copiada |
| Arrastar a captura para um app | ✅ Ctrl + arrastar a captura fixada, ou o botão Arrastar no editor |

## 9. Área de transferência 2.0
| Função | Estado | Como usar na busca (Alt+Espaço) |
|---|---|---|
| Busca instantânea, favoritos | ✅ | digite; `fixados` mostra só os fixados |
| Coleções | ✅ novo | `#trabalho` + Ctrl+P guarda a cópia na coleção; `#trabalho` lista |
| Filtros por tipo | ✅ novo | `links`, `codigos`, `erros` |
| Colar sem formatação | ✅ novo | `texto puro` |
| Maiúsculas/minúsculas/iniciais | ✅ novo | `maiusculas`, `minusculas`, `titulo` |
| Tirar espaços e quebras de linha | ✅ novo | `sem espacos`, `uma linha` |
| Copiar caminho de arquivos | ✅ novo | `caminho` (com arquivos selecionados no Explorer) |
| Extrair links, cores, e-mails | ✅ novo | `links`, `cores`, `emails` (do último texto copiado) |
| Apagar depois de um tempo | ✅ novo | Configurações › Área de transferência › Apagar cópias antigas |
| Apps ignorados | ✅ novo | Ctrl+I numa cópia; programas de senha sempre ignorados |
| Modo privado temporário | ✅ novo | `privado 30` (minutos) · `privado sair` |
| Proteções "não guardar" | ✅ mantidas | |

## 10. Organização da área de trabalho
- ✅ Organizar por tipo (pastas, atalhos, documentos, imagens, vídeos, músicas, compactados): busca "organizar área de trabalho" ou Configurações › Área de trabalho. Guarda o arranjo antes; "voltar ícones" desfaz.
- ✅ Grupos de vidro: painel translúcido com título atrás de cada grupo, na camada do papel de parede (sem injetar nada no Explorer). Somem quando os ícones são escondidos.
- ✅ Esconder/mostrar ícones: busca "esconder ícones" e clique duplo num espaço vazio (desligado por padrão; liga em Configurações).
- ✅ Guardar arranjo: automático a cada 5 min, um por combinação de monitores; "guardar ícones" na busca.
- ✅ Voltar ao reconectar monitor: 4 s depois da troca, devolve o arranjo daquela combinação.
- ✅ Regras para arquivos novos: um arquivo novo vai para o grupo do tipo dele (.pdf → Documentos). Desligado por padrão (Configurações › Área de trabalho ou `regras` na busca). Espera você terminar de digitar o nome.
- ✅ Área temporária: `área temporária` na busca cria a pasta "Temporário (Vitral)" na área de trabalho; o que fica lá mais de 7 dias vai para a Lixeira (dá para recuperar).
- ✅ Grupos virtuais: `grupo virtual Trabalho` na busca. Painel de atalhos no fundo da tela (não some com Windows + D); arraste arquivos, pastas ou programas para dentro; botão direito tira ou apaga.
- ✅ Mover e mudar o tamanho dos grupos: `editar grupos` na busca; os ícones de dentro vão junto; Esc termina.
⚠️ Mexer na posição dos ícones do Explorer sem injetar DLL só é possível pela interface `IFolderView` da área de trabalho (pública). Vou usá-la; os grupos ficam em janelas nossas atrás dos ícones.

## 11. Múltiplos monitores
| Função | Estado |
|---|---|
| Mandar janela para outro monitor | ✅ (`monitor 2` na busca) |
| Restaurar janelas ao reconectar | ✅ automático (Configurações › Área de trabalho › Janelas no lugar): cada janela volta para onde estava quando o monitor volta; o Flow continua com os layouts salvos |
| Ilha no monitor escolhido ou **seguindo o mouse** (menu da ilha › Monitor) | ✅ |
| Lembrar ilha e dock por combinação de monitores (volta sozinho ao reconectar) | ✅ |
| Um dock em cada monitor ao mesmo tempo | 📝 proposta (ver abaixo) |
| Brilho por monitor | ✅ busca `brilho 2 70` (DDC/CI nos externos, tela do notebook direto) |
| Papel de parede por monitor ou panorâmico | ✅ busca `papel de parede monitor 2` / `papel de parede panoramico` (pelo próprio Windows: 0 MB) |

## 12. Vitral Command
✅ pronto: brilho, volume, mudo, timer, foco, tema, cor, monitor, traduzir, converter, topo, transparência, acordado, desligar/suspender em, QR, relógios mundiais, proporções e as ferramentas de texto do item 9. Projetos (ex.: "artcraft") abrem pela busca de projetos que já existia.

## 13. Personalização visual com prévia ao vivo
- ✅ Os 8 temas novos (Crystal Clear, Midnight, Graphite, Frost, Aurora, Obsidian, Minimal, OLED Black): menu da ilha › Tema, Configurações › Temas, ou a busca (`tema midnight`).
- ✅ Editor visual (Configurações › Vidro e efeitos): refração, transparência, borda, reflexos, granulação, sombras, cantos, velocidade e elasticidade das animações. Muda na hora no dock, barra e ilha (a prévia é o próprio Vitral); "Voltar ao padrão" desfaz.
- Desfoque: segue o nível em Configurações › Vidro e efeitos › Qualidade do vidro. Cor adaptativa: Cor de destaque › "Do papel de parede" (já existia).
- 📝 Vários docks ao mesmo tempo (um por monitor): não feito. O dock já aparece em qualquer monitor ao encostar o mouse na borda de baixo (0 MB a mais). Docks simultâneos custariam ~3–5 MB cada e mexeriam em ~40 pontos do código; fica como proposta, para o Thiago decidir.

## 14. Celular
✅ pronto: arquivos nos dois sentidos, QR cifrado, desligado por padrão; touchpad, teclado, mídia e apresentação (já existiam);
texto nos dois sentidos (no PC: `celular seu texto`; no celular: aba Texto), área de transferência do PC só com permissão (o PC pergunta; vale 10 min por aparelho),
links do celular abertos no navegador do PC, fotos e vídeos vão para Imagens › Vitral (celular), progresso de arquivos grandes na ilha, lista de aparelhos na janela do QR Code.
⚠️ A página do celular ainda está só em português (o resto do Vitral tem 8 idiomas).

## 15. Central de saúde
✅ pronto (Configurações › Diagnóstico › Central de saúde): RAM e CPU, estimativas por parte (marcadas como estimativa), GPU do vidro, histórico de 24 h com aviso de memória subindo, tempos de abertura, erros do registro, captura do vidro, modo de segurança, voltar às configurações de um dia anterior (7 cópias automáticas).
✅ partes lentas (tempo de desenho de ilha, dock, barra, busca e Alt+Tab, com aviso "lenta") e reiniciar uma parte sozinha (Configurações › Diagnóstico › Reiniciar uma parte: dock, barra, vidro, busca ou celular).

## 3. Pequenos recursos
| Função | Estado |
|---|---|
| Sempre no topo, transparência de janela, QR, desligar agendado, manter acordado, relógios mundiais, proporções | ✅ (Vitral Command) |
| Conta-gotas global (`conta-gotas` na busca) e lupa (`lupa`, a do Windows) | ✅ |
| Régua de pixels (`régua`: arraste, R gira, setas 1 px, rodinha muda o tamanho) | ✅ |
| Renomear em lote (`renomear Férias #`, desfaz com `renomear desfazer`), achar duplicados (`duplicados`), o que ocupa espaço (`espaço`) | ✅ |
| Expansor de texto (Configurações › Ferramentas; abreviações em `expansoes.txt`, `{data}` e `{hora}`) | ✅ desligado por padrão; só lê o teclado enquanto ligado, guarda só as últimas 40 letras na memória |
| Pastas favoritas (`favoritar` / `fav`), histórico de arquivos (`recentes`), monitor de internet (`internet`; aviso automático em Configurações, desligado por padrão) | ✅ |
| Notas flutuantes (`nota flutuante texto` ou `post-it`), calendário ampliado (seta no topo do calendário: mês + próximos 14 dias), modo leitura (`modo leitura`) | ✅ |

## Por último (pedido de 12/12): reorganizar as configurações
✅ Feito. As 20 páginas abaixo, com as opções antigas redistribuídas (nenhuma sumiu; algumas aparecem em duas páginas, como "Vidro ao vivo" em Vidro e efeitos e em Desempenho).

```
Visão geral
APARÊNCIA      Dock · Ilha dinâmica · Barra superior · Vidro e efeitos · Temas · Área de trabalho
PRODUTIVIDADE  Ambientes · Automações · Pesquisa · Área de transferência · Ferramentas
INTEGRAÇÕES    Inteligência artificial · Celular · Aplicativos
SISTEMA        Monitores · Atalhos · Desempenho · Privacidade · Diagnóstico
```
Com:
- ✅ Busca: caixa no alto da lista (ou só começar a digitar; Ctrl+F). Sem diferença de acento; procura no nome, na explicação e no nome da página, em português e no idioma escolhido.
- ✅ Prévia visual: nas páginas Dock, Ilha dinâmica, Barra superior, Vidro e efeitos e Temas, uma tela pequena mostra barra, ilha e dock como estão (posição, tamanho, ampliação, formato da ilha), com a parte da página contornada.
- ✅ Desfazer: botão no alto (e Ctrl+Z) desfaz as mudanças uma a uma, enquanto a janela está aberta. Botões que abrem janelas ou apagam listas não entram.
- ✅ Impacto no consumo: etiqueta "Consumo leve / médio / alto" nas opções que gastam algo; a Visão geral mostra a memória de agora, o que está ligado e o que cada etiqueta quer dizer.