# Vitral

Dock, barra superior e ilha dinâmica para Windows 10 e 11, com o efeito Vidro Líquido,
feito para gastar pouca RAM e CPU. Plano completo em [docs/PLANO.md](docs/PLANO.md);
regras do projeto em [CLAUDE.md](CLAUDE.md); medições em [BENCHMARKS.md](BENCHMARKS.md).

**Situação:** Fase 0 (protótipo do Vidro Líquido). Ainda não substitui a barra do Windows.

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

## Ilha dinâmica (`vitral.exe`)

Fica no topo do monitor principal, sobre o Vidro Líquido. **Não mexe na barra de tarefas do Windows.**

Abrir:

```powershell
& "C:\Users\Thiago Oliveira\Documents\Vitral\target\release\vitral.exe"
```

O que ela faz:
- **Música** de qualquer player que fale com o Windows (Spotify, YouTube no navegador, Media Player…): capa, nome, progresso, botões anterior/tocar/próxima. Pausas curtas não fecham a ilha. O vidro ganha um toque da cor da capa.
  - Clique na **barra de progresso** para pular para aquele ponto da música.
  - Clique na **capa ou no nome** para trazer o player para a frente.
  - **Rodinha do mouse** sobre a ilha muda o volume (2% por clique da rodinha).
  - **Barrinhas que dançam com o som**: desligadas por padrão (gastam ~0,5% de CPU enquanto a música toca); ligue no menu.
- **Abre com o Windows** (ligado por padrão). Para desligar: botão direito na ilha → "Abrir com o Windows". Se você desativar o Vitral na aba "Inicializar" do Gerenciador de Tarefas, a ilha respeita.
- **Letras sincronizadas** (LRCLIB): a linha cantada aparece na ilha; aberta, mostra também a próxima linha, apagada. É a única função que usa a internet; desligue no menu do botão direito. As letras ficam guardadas em `%APPDATA%\Vitral\cache\letras`.
- **Avisos** de volume, brilho (tela do notebook), saída de som/fone (com bateria, se o Bluetooth informar), carregador ligado/desligado e bateria fraca (20% e 10%).
- **Temporizador**: abra a ilha sem música e escolha 5, 15, 25 ou 45 min. A contagem aparece na pílula (ou como ícone, se houver música); no fim, aviso e um bip.
- **Câmera e microfone em uso**: bolinhas na pílula enquanto algum app usa.
- **Agentes de IA** (Claude Code etc.): veja [docs/AGENTES.md](docs/AGENTES.md). Com a ilha aberta, aparece quem está trabalhando e há quanto tempo.
- Mouse parado sobre a ilha (ou clique) abre: relógio, data e temporizador, ou o player completo. Ao tirar o mouse, ela espera um instante antes de fechar.
- Some sozinha em tela cheia e jogos.

Atalhos: `Ctrl+Alt+Shift+I` esconde/mostra, `Ctrl+Alt+Shift+Q` fecha.
Botão direito: qualidade do vidro, **formato** (ilha flutuante ou notch colada no topo), **tamanho** (pequena/normal/grande), **abrir a ilha** (ao parar o mouse ou só ao clicar), **monitor** (com mais de um), ilha discreta (linha fina quando parada), barrinhas que dançam, letras, abrir com o Windows, aparecer nos prints, esconder, sair.
As escolhas ficam salvas em `%APPDATA%\Vitral\config.ini` (com cópia `config.ini.bak`).

Demonstração para fotos: `vitral.exe --prints --demo aberta|musica|musica-aberta|volume|brilho|fone|agente|temporizador|temporizador-aberta|temporizador-curto|bateria|bateria-fraca|fim-temporizador|notch`.

## Medir

```powershell
powershell -ExecutionPolicy Bypass -File scripts\medir.ps1 -Processo glass-lab -Minutos 10
```

Os resultados ficam em `medicoes\` (CSV + `resumos.jsonl`).
