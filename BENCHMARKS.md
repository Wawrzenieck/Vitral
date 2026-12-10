# Medições do Vitral

Medido com `scripts/medir.ps1` (RAM = "Working Set - Private", a coluna "Memória" do
Gerenciador de Tarefas; CPU = % da máquina inteira). Build release.
Os CSVs ficam em `medicoes/` (fora do git); os resumos em `medicoes/resumos.jsonl`.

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
