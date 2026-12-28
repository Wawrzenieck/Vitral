# Avisos de agentes de IA na ilha

A ilha mostra quando um agente de IA (Claude Code, Codex, scripts seus…) começa a trabalhar,
termina ou precisa de você. Qualquer programa pode avisar chamando o `vitral.exe`:

```
vitral.exe --agente "Nome do agente" trabalhando ["texto"]
vitral.exe --agente "Nome do agente" aguardando ["texto"]
vitral.exe --agente "Nome do agente" pronto ["texto"]
vitral.exe --agente "Nome do agente" erro ["texto"]
```

- `trabalhando` e `aguardando`: a ilha mostra o resumo dos agentes ativos.
- `pronto` e `erro`: a sessão fica em **Agentes** por até 30 minutos.
- A ilha tenta identificar o projeto pela pasta atual. Use `--projeto "Nome ou caminho"` para indicar outro projeto e `--sessao "identificador"` para separar sessões do mesmo agente no mesmo projeto. Passe os mesmos valores ao atualizar o estado.
- O texto é opcional (até 200 letras).
- Se o Vitral não estiver rodando, o comando termina sem mostrar um aviso.

## Claude Code

O Claude Code roda comandos em certos momentos ("hooks"). Para ligar os avisos, coloque isto
no arquivo `C:\Users\<você>\.claude\settings.json` (junte com o que já existir lá). Troque o
caminho se o `vitral.exe` estiver em outro lugar.

```json
{
  "hooks": {
    "UserPromptSubmit": [
      { "hooks": [ { "type": "command", "command": "\"D:/Code/Software/Vitral/target/release/vitral.exe\" --agente \"Claude Code\" trabalhando" } ] }
    ],
    "Notification": [
      { "hooks": [ { "type": "command", "command": "\"D:/Code/Software/Vitral/target/release/vitral.exe\" --agente \"Claude Code\" aguardando \"precisa de você\"" } ] }
    ],
    "Stop": [
      { "hooks": [ { "type": "command", "command": "\"D:/Code/Software/Vitral/target/release/vitral.exe\" --agente \"Claude Code\" pronto \"terminou\"" } ] }
    ]
  }
}
```

- **UserPromptSubmit**: você mandou uma mensagem → "trabalhando".
- **Notification**: o Claude Code está esperando uma resposta ou permissão sua → "precisa de você".
- **Stop**: terminou de responder → "terminou".

### Permitir ou negar pela ilha

Em **Configurações › Inteligência artificial › Permitir ou negar pela ilha**, o Vitral liga também o
evento `PermissionRequest`. Quando o Claude Code vai pedir permissão, a ilha mostra o pedido inteiro
com os botões **Permitir**, **Negar** e **Ver no terminal**.

```json
"PermissionRequest": [
  { "hooks": [ { "type": "command", "command": "C:/caminho/do/vitral.exe", "args": ["--agente", "Claude Code", "perguntar"], "timeout": 130 } ] }
]
```

- Comando longo demais para caber no cartão: a ilha não oferece "Permitir"; responda no terminal.
- Mudança de arquivo: a ilha mostra o caminho e quantas linhas entram e saem, não o conteúdo.
- Sem resposta em 2 minutos, com a ilha escondida ou o Vitral fechado, nada é decidido: o Claude Code
  pergunta no terminal, como sempre. As regras de permissão dele continuam valendo.

Para testar sem o Claude Code, rode num terminal (PowerShell):

```powershell
& "D:\Code\Software\Vitral\target\release\vitral.exe" --agente "Teste" pronto "funcionou"
```
