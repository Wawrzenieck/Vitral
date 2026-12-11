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
      { "hooks": [ { "type": "command", "command": "\"C:/Users/Thiago Oliveira/Documents/Vitral/target/release/vitral.exe\" --agente \"Claude Code\" trabalhando" } ] }
    ],
    "Notification": [
      { "hooks": [ { "type": "command", "command": "\"C:/Users/Thiago Oliveira/Documents/Vitral/target/release/vitral.exe\" --agente \"Claude Code\" aguardando \"precisa de você\"" } ] }
    ],
    "Stop": [
      { "hooks": [ { "type": "command", "command": "\"C:/Users/Thiago Oliveira/Documents/Vitral/target/release/vitral.exe\" --agente \"Claude Code\" pronto \"terminou\"" } ] }
    ]
  }
}
```

- **UserPromptSubmit**: você mandou uma mensagem → "trabalhando".
- **Notification**: o Claude Code está esperando uma resposta ou permissão sua → "precisa de você".
- **Stop**: terminou de responder → "terminou".

Para testar sem o Claude Code, rode num terminal (PowerShell):

```powershell
& "C:\Users\Thiago Oliveira\Documents\Vitral\target\release\vitral.exe" --agente "Teste" pronto "funcionou"
```
