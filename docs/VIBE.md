# Vitral para vibe coders — trilha de funções

Pedido do Thiago (10/12/2026): o Vitral deve ser o melhor nesse tipo de software e ter um foco
forte em quem programa conversando com IAs ("vibe coding"). Esta trilha corre junto das fases
do `PLANO.md`; cada item segue as mesmas metas de RAM/CPU (módulo desligado = 0 MB).

## Já feito
- **Avisos de agentes na ilha** (Fase 3): Claude Code, Codex ou qualquer script avisa
  "trabalhando / pronto / erro / precisa de você" (`docs/AGENTES.md`).
- **Uso das IAs na barra** (10/12/2026): sessão de 5 h, semana e quando renova.
  ChatGPT/Codex lido dos arquivos locais do Codex (sem internet). Claude: liga no menu da barra
  (consulta o servidor da Anthropic com o login do Claude Code; no máximo 1 vez a cada 3 min).
- **Aviso de limite na ilha**: passou de 80% da sessão/semana, ou o limite renovou.
- **Avisos do Claude Code com um clique** (menu da barra), com cópia do `settings.json` antes.
- **PC não dorme sozinho com agente trabalhando** (a tela pode apagar; agente esquecido sai em 3 h).
- **Servidores abertos na barra** (`</> N`): porta e programa, com Abrir, Copiar endereço e Parar.

- **Busca rápida** (Alt+Shift+Espaço, ou a lupa da barra; Alt+Espaço quando estiver livre):
  apps, projetos recentes (do Claude Code, Codex e editores, com ramo e mudanças do git), prompts
  prontos, histórico do que foi copiado (reconhece código, erro e link), contas, configurações e
  pesquisa na web. Projeto: Enter abre no editor, Shift+Enter terminal, Alt+Enter Claude Code,
  Ctrl+Enter pasta. Copiados e prompts: Enter cola na janela de antes.
- **Recortar a tela para a IA** (na busca): a ilha avisa quando a imagem está pronta para colar.
- **Arquivos na busca**: pelo Everything quando ele está aberto (o PC inteiro, na hora, sem pastas
  internas), senão pelas pastas do usuário. Enter abre, Ctrl+Enter mostra na pasta, Shift+Enter copia o caminho.
- **Imagens copiadas** no histórico (até 6, numa pasta temporária limpa ao abrir e fechar).
- **Prateleira**: solte arquivos na ilha ou na busca; arraste da busca para o chat da IA, e-mail etc.
- **Menu Iniciar do Vitral** (botão Iniciar da barra): mais usados, projetos, todos os apps, energia.
- Menu da barra › Busca rápida: escolher o atalho, Iniciar do Vitral, imagens, esvaziar prateleira.

## Próximos (em ordem)
1. **Uso do Claude**: consultar o uso do plano com o login do Claude Code já salvo no PC.
   Precisa da autorização do Thiago (usa a internet e um login dele). Liga/desliga no menu.
2. **Uso do Gemini/Antigravity**: estudar a API local do Antigravity (só enquanto ele está aberto).
3. **Aviso de limite**: a ilha avisa ao passar de 80% e quando a sessão renova
   ("o Codex voltou").
4. **Instalar os avisos do Claude Code com um clique** (menu da barra), em vez de editar o
   `settings.json` à mão; o mesmo para o Codex (`notify` no `config.toml`).
5. **Ilha de agentes com vários ao mesmo tempo**: lista dos agentes trabalhando, tempo de cada um,
   clique leva à janela/terminal certo.
6. **Servidores de desenvolvimento**: a barra mostra as portas abertas (3000, 5173, 8080…),
   com abrir no navegador, copiar o endereço e parar o processo.
7. **Projetos recentes**: lançador com as pastas de projeto (VS Code, Cursor, terminal, pasta),
   e o ramo do git e se há mudanças.
8. **Prateleira de prompts**: textos prontos para colar (atalho), com variáveis.
9. **Print direto para a IA**: atalho que recorta a tela e deixa a imagem pronta para colar.
10. **Histórico da área de transferência com código** (Fase 5): reconhece código e erros,
    com realce e "copiar sem formatação".
11. **Modo foco de vibe coding**: Pomodoro + não perturbe + esconde distrações, com a ilha
    mostrando só os agentes.
12. **Bateria e rede para quem deixa agentes rodando**: avisar antes de o PC dormir com um
    agente trabalhando (e opção de impedir o sono enquanto houver agente ativo).

## Das concorrentes (para conferir na Fase 11)
Seelen UI (tiling, áreas de trabalho, lançador, barra), Dock Productivity (dock, prévias,
produtividade), NotchPixel (ilha, música, avisos). A lista completa e a ordem estão no `PLANO.md`.
