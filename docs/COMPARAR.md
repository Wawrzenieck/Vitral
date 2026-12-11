# Como comparar o Vitral com os concorrentes

O objetivo é medir todos do mesmo jeito, no mesmo PC, com funções equivalentes ligadas.
Os concorrentes não estão instalados neste PC; instalar e testar é com você.

## Regras para a comparação ser justa
1. Feche os outros programas pesados (navegador, jogos) e espere 2 minutos com o PC parado.
2. Rode **um programa de cada vez**. Feche o anterior antes do próximo (o Vitral fecha pelo
   menu da ilha > Sair; a barra do Windows volta sozinha).
3. Ligue funções parecidas em todos: dock + barra superior (ou ilha/notch) + relógio + bandeja.
4. Deixe cada um aberto 2 minutos antes de medir e meça **10 minutos** parado.
5. Use sempre o mesmo script, que soma **todos os processos** do programa (o Seelen UI, por
   exemplo, usa vários processos do WebView2, e o Gerenciador de Tarefas mostra só parte deles).

## Comandos (no PowerShell, dentro da pasta do Vitral)
Descubra o nome do processo no Gerenciador de Tarefas > Detalhes (sem o ".exe").

```powershell
powershell -ExecutionPolicy Bypass -File scripts\medir-arvore.ps1 -Processo vitral -Minutos 10
```
```powershell
powershell -ExecutionPolicy Bypass -File scripts\medir-arvore.ps1 -Processo seelen-ui -Minutos 10
```
Para Dock Productivity e NotchPixel, troque `-Processo` pelo nome que aparecer em Detalhes.

## Onde anotar
Copie as duas linhas do resultado (RAM e CPU) para a tabela "Comparação com os concorrentes"
do `BENCHMARKS.md`, ou me mande que eu anoto.
