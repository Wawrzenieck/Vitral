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

## Medir

```powershell
powershell -ExecutionPolicy Bypass -File scripts\medir.ps1 -Processo glass-lab -Minutos 10
```

Os resultados ficam em `medicoes\` (CSV + `resumos.jsonl`).
