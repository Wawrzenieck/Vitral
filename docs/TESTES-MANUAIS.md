# Testes manuais (para o Thiago)

Marque cada item depois de testar. Se algo der errado, mande o arquivo mais novo de
`%APPDATA%\Vitral\logs` e diga o que fez.

Abrir o Vitral:

```powershell
& "C:\Users\Thiago Oliveira\Documents\Vitral\target\release\vitral.exe"
```

## Dock
- [ ] Arraste um atalho da área de trabalho e solte num espaço vazio do dock: ele fica fixado.
- [ ] Arraste um arquivo de texto e solte em cima do Bloco de Notas no dock: o arquivo abre nele.
- [ ] Botão direito no dock → "Novo grupo de apps". Solte 2 ou 3 atalhos em cima do grupo.
      Clique no grupo: aparecem os apps; escolha um e ele abre.
- [ ] Botão direito num app fixado (inclusive um app da Loja) → "Adicionar a um grupo" → o grupo: ele aparece na lista do grupo.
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
- [ ] Com 2 idiomas de teclado, aparece "ENG BR" (ou parecido) ao lado do relógio; o clique troca.
- [ ] Botão direito na barra → "Mostrar uso de CPU, memória e rede": aparecem CPU, RAM, ↓ e ↑.
      Baixe algo e veja a velocidade subir.
- [ ] Clique no logo (botão Iniciar da barra): abre o menu do sistema de vidro.

## Ilha
- [ ] Botão direito na ilha → Posição: teste "No topo, à esquerda", "Na lateral direita" e volte para "No topo, no meio".
- [ ] Botão direito na ilha → Tema → "Abrir a pasta dos temas…": abre a pasta com "Pôr do sol.ini".
      Escolha o tema "Pôr do sol" e depois volte para o seu tema.

## Área de trabalho
- [ ] Configurações → Área de trabalho → Papel de parede "Aurora". No notebook, tire da tomada:
      em até 5 s a Aurora para. Ponha na tomada: volta a se mexer.
      (Para não pausar, desligue "Pausar na bateria".)

## Aviso de atualização
- [ ] Na próxima versão instalada pela Loja ou pelo winget, a ilha mostra "Atualizado para a versão …".

## Pacote (opcional, precisa do Modo de desenvolvedor, que já está ligado)

```powershell
powershell -ExecutionPolicy Bypass -File "C:\Users\Thiago Oliveira\Documents\Vitral\packaging\msix\montar.ps1"
```

```powershell
powershell -ExecutionPolicy Bypass -File "C:\Users\Thiago Oliveira\Documents\Vitral\packaging\msix\instalar-teste.ps1"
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
