<div align="center">

<img src="packaging/icone/vitral-512.png" width="112" alt="Ícone do Vitral">

# Vitral

**Um vidro novo para o seu Windows.**<br>
Dock, barra superior e ilha dinâmica num só app leve e nativo, para Windows 10 e 11.

[English](README.md) · **Português**

[**Baixar**](https://github.com/Wawrzenieck/Vitral/releases/latest) ·
[**Ver o vídeo**](https://github.com/Wawrzenieck/Vitral/releases/download/v0.9.0/Vitral-video-pt.mp4) ·
[**Guia completo**](docs/GUIA.pt-BR.md)

<img src="docs/imagens/pt/capa.jpg" width="880" alt="Vitral, para Windows 10 e 11">

</div>

> [!NOTE]
> **Versão atual: 0.12.1.** O Vitral é atualizado constantemente, com novidades e melhorias.

## Veja em movimento

| O dock acompanha o mouse | A janela escorre para o ícone |
|---|---|
| ![Ícones do dock crescendo em onda sob o mouse](docs/imagens/pt/anim-dock.webp) | ![Uma janela escorrendo para o ícone do dock e voltando](docs/imagens/pt/anim-genio.webp) |
| **Sua música mora na ilha** | **Neva no dock** |
| ![Ilha aberta com capa, letra e controles](docs/imagens/pt/anim-ilha.webp) | ![Neve se acumulando no dock](docs/imagens/pt/anim-neve.webp) |

*Imagens do vídeo de apresentação. A interface é a do próprio Vitral; a música, os arquivos e os nomes são inventados.*

## O que ele faz

### Ilha

Fica no topo da tela e cresce quando você precisa.

- Capa, progresso e controles do que estiver tocando, com a letra acompanhando a música.
- Volume, brilho, fones, bateria e notificações do Windows.
- Temporizador e sessões de foco, e bolinhas que mostram quando a câmera ou o microfone está em uso.
- Agentes de IA: veja quando o Claude Code, o Codex ou um script seu está trabalhando, terminou ou espera por você.

<img src="docs/imagens/pt/ilha.jpg" width="880" alt="Ilha aberta com o player de música e a letra">

### Dock

- Ampliação em onda, prévia das janelas ao vivo, grupos de apps, pilhas de pastas e três conjuntos de apps fixados.
- Em qualquer borda da tela, em qualquer monitor, ou um dock em cada monitor.
- Fica no lugar da barra de tarefas do Windows. Um programa vigia, bem pequeno, devolve a barra se o Vitral fechar ou travar.

### Todas as janelas de uma vez

`Ctrl+Alt+J` mostra todas as janelas abertas e áreas de trabalho. `Win+Alt` com as setas organiza as janelas lado a lado.

<img src="docs/imagens/pt/visao-janelas.jpg" width="880" alt="Visão com todas as janelas abertas">

### Barra superior

Ícones da bandeja, rede, som, bateria, relógio, calendário e clima, com uma central de controle a um clique.

| Controles | Calendário e clima |
|---|---|
| ![Central de controle com rede, som e bateria](docs/imagens/pt/controles.jpg) | ![Painéis de calendário e clima](docs/imagens/pt/dia.jpg) |

### E o resto

- **Busca rápida:** apps, arquivos, projetos, histórico do que foi copiado, contas e comandos.
- **Visualizador de fotos:** zoom, girar, cortar, luz e cor, desenhar e comparar lado a lado. Pode ser o visualizador padrão do Windows e, fechado, não usa memória.
- **Explorador de arquivos:** nativo, com abas, dois lados, prévia e compactados abertos como pastas (`Ctrl+Alt+E`).
- **Roda de conversão:** converta imagens, documentos, áudio e vídeo, ou reduza uma foto para 200 KB (`Ctrl+Alt+C`).
- **Captura:** gravação de tela em MP4 ou GIF, anotação, leitura de texto na imagem, régua e conta-gotas.
- **Área de trabalho:** papel de parede animado ou em vídeo, widgets que você arrasta para onde quiser e grupos de ícones.
- **Celular:** troque arquivos e controle o PC pela rede local, sem app no celular. Vem desligado.
- **Jogos:** o Vitral some por completo no monitor do jogo; faixa de FPS, CPU e GPU, e um navegador rápido que fica por cima do jogo.
- **Visual:** Vidro Líquido e outros temas, claro, escuro ou seguindo o sol, temas instaláveis e pacotes de ícones.

<img src="docs/imagens/pt/fotos.jpg" width="880" alt="Visualizador de fotos com o painel de luz e cor aberto">

| Claro ou escuro | Roda de conversão |
|---|---|
| ![Tema claro](docs/imagens/pt/claro.jpg) | ![Roda de conversão com a opção de reduzir escolhida](docs/imagens/pt/roda.jpg) |

A interface está em oito idiomas: português, inglês, espanhol, francês, italiano, russo, japonês e chinês simplificado.
O Vitral abre no idioma do seu Windows.

## Instalar

1. Baixe `Instalar-Vitral.exe` na [página da versão](https://github.com/Wawrzenieck/Vitral/releases/latest) e abra.
2. O Windows pode mostrar "O Windows protegeu o computador", porque o programa ainda não tem assinatura digital. Clique em **Mais informações** e depois em **Executar assim mesmo**.

Ele instala só para o seu usuário e não pede administrador. Para escolher a pasta, use **Configuração avançada**. Para remover: Configurações do Windows › Aplicativos › Vitral.

**Requisitos:** Windows 10 versão 2004 ou mais nova, ou Windows 11, 64 bits (x64).

## Atalhos

| Teclas | O que faz |
|---|---|
| `Alt+Espaço` | Busca rápida (se já estiver em uso, vale outro atalho livre) |
| `Ctrl+Alt+J` | Todas as janelas de uma vez |
| `Ctrl+Alt+E` | Explorador de arquivos |
| `Ctrl+Alt+C` | Converter os arquivos selecionados |
| `Ctrl+Alt+P` | Prévia do arquivo selecionado |
| `Ctrl+Alt+Espaço` | Assistente de IA (se já estiver em uso, vale outro livre; veja em Configurações › Atalhos) |
| `Ctrl+Alt+A` | Ações de IA no texto selecionado |
| `Win+D` | Mostrar a área de trabalho em todos os monitores; de novo, as janelas voltam |
| `Alt+1` a `Alt+9` | Abrir ou trazer um app do dock |
| `Ctrl+Alt+Shift+S` | Configurações |
| `Ctrl+Alt+Shift+I` | Esconder ou mostrar a ilha |
| `Ctrl+Alt+Shift+F12` | **Emergência:** devolver a barra de tarefas do Windows |

## Feito para ser leve

O Vitral é escrito em Rust e desenha direto na placa de vídeo. Não há página de internet por trás da interface; só o navegador
rápido usa o WebView2, e só enquanto está aberto. Módulo desligado não gasta memória.

Com dock, barra e ilha ligados, as medições recentes em repouso no notebook de teste (Windows 10) deram em média **12 a 25 MB de
memória privada e menos de 0,5% de CPU**. O limite do projeto é 40 MB. Os recursos mais novos (janela que escorre, um dock por
monitor, neve e vidro leve) ainda não foram medidos. Todos os números, bons ou ruins, estão em [BENCHMARKS.md](BENCHMARKS.md).

## Privacidade

- Sem anúncios e sem rastreamento de uso.
- As configurações ficam no seu PC, em `%APPDATA%\Vitral`.
- Só usam a internet as funções que precisam dela, como letras (LRCLIB), capas de álbum (MusicBrainz, desligada por padrão), clima (Open-Meteo), uso das IAs e o aviso de versão nova (uma pergunta por dia ao GitHub). As letras e o aviso de versão vêm ligados e podem ser desligados.
- Nada é injetado no Explorador do Windows.

## Para quem programa

Precisa do [Rust](https://rustup.rs) estável e do Visual Studio Build Tools com C++ e Windows SDK.

```powershell
cargo build --release
```

```powershell
cargo test --release
```

| Pasta | O que tem dentro |
|---|---|
| `apps/vitral` | O app: ilha, dock, barra, busca, explorador e configurações |
| `apps/vitral-guard` | O vigia que devolve a barra do Windows |
| `apps/vitral-setup` | O instalador |
| `apps/glass-lab` | Laboratório do efeito de vidro |
| `crates` | Partes compartilhadas: desenho, vidro, mídia, letras, conversão, sistema |
| `shaders` | Shaders do vidro e do papel de parede (HLSL) |
| `packaging` | Ícone, pacote MSIX e arquivos do winget |
| `docs` | Guias, plano e imagens |

**Documentos:** [guia completo](docs/GUIA.pt-BR.md) · [guia em inglês](docs/GUIDE.md) · [avisos de agentes de IA](docs/AGENTES.md) · [plano](docs/PLANO.md) · [testes manuais](docs/TESTES-MANUAIS.md)

## Vídeos

| | Português | Inglês |
|---|---|---|
| Horizontal | [Assistir](https://github.com/Wawrzenieck/Vitral/releases/download/v0.9.0/Vitral-video-pt.mp4) | [Assistir](https://github.com/Wawrzenieck/Vitral/releases/download/v0.9.0/Vitral-video-en.mp4) |
| Vertical | [Assistir](https://github.com/Wawrzenieck/Vitral/releases/download/v0.9.0/Vitral-video-vertical-pt.mp4) | [Assistir](https://github.com/Wawrzenieck/Vitral/releases/download/v0.9.0/Vitral-video-vertical-en.mp4) |

## Licença

Copyright © 2026 Thiago Oliveira.

O Vitral é um programa livre, sob a [Licença Pública Geral GNU (GPL), versão 3](LICENSE). Você pode usar, estudar, mudar e compartilhar.
Se distribuir uma versão sua, o código dela precisa estar disponível com a mesma licença. O Vitral não tem garantia.

Fotos WebP são lidas com a [image-webp](https://github.com/image-rs/image-webp), sob a licença MIT ou Apache 2.0.
