# Doca

Uma dock de vidro no lugar da barra de tarefas do Windows 11, com launchpad, painel de controles, bandeja,
notificações e histórico do que foi copiado. Feita em Rust, sem telemetria e sem pedir administrador.

## Instalar

Baixe o `Doca-Setup-<versão>.exe` em Releases e abra. Precisa de Windows 11 de 64 bits (x64).

O instalador não é assinado: se o SmartScreen avisar, use **Mais informações > Executar assim mesmo**.
Ela passa a iniciar com o Windows; dá para desligar isso em **Configurações…**, no menu do botão direito da dock.

## Atualizar

Ao abrir e uma vez por dia, a Doca pergunta ao GitHub se há versão nova; nada sobre você ou o computador vai junto,
além do que toda conexão mostra, como o seu endereço IP. Havendo uma, aparece uma seta ao lado do relógio, e só
instala quando você clica em **Atualizar**. Dá para desligar a procura em **Configurações > Sobre**.

Cada atualização é assinada com uma chave que não fica no GitHub, e a Doca recusa a que não tiver essa assinatura.
Da 0.10 para a 0.11 ainda é preciso baixar o instalador.

| Atalho | Abre |
|---|---|
| Tecla Windows | launchpad |
| Ctrl+Alt+Espaço | launchpad |
| Win+Alt+V | copiados |
| Win+1 a Win+9 | o programa naquele lugar da dock |
| Alt+Tab | as janelas abertas, ao vivo |

Para mover a dock, arraste pelos pontinhos à esquerda do primeiro ícone; solta, ela vai para o
mais perto de 25 pontos da tela. A barra do relógio tem os seus pontinhos e anda separada. Solta encostada
na dos ícones, as duas viram uma só, com o relógio do lado por onde chegou: em cima, embaixo, à esquerda ou à
direita. Para separar, puxe o relógio pelos pontinhos. As pontas e o separador mudam o
tamanho. Ao arrastar, uma sombra mostra onde ela vai parar. Em **Configurações… > Posição** ela fica
na horizontal ou na vertical, e uma miniatura da tela deixa arrastar cada barra para o seu lugar; cada orientação
lembra o dela. O resto fica em **Configurações…**, no menu do botão direito do fundo: em grupos, com uma
busca, e cada mudança vale na hora. **Restaurar** volta tudo ao começo, menos os fixados e as pastas.
A barra dos ícones e a do relógio têm cada uma o seu jeito longe do ponteiro: ficar à vista, encolher até um ícone (ou só a hora) ou se esconder.

- **Ícones:** arraste para mudar de lugar; um programa aberto, arrastado para o meio dos fixados, fica fixado. O
  botão direito mostra os arquivos recentes e, entre outras coisas, **Forçar fechamento**.
- **Arquivos:** solte num ícone para abrir com aquele programa, numa pasta para mover para lá ou na Lixeira. Solte
  uma pasta no ícone do launchpad para fixá-la na dock.
- **Lixeira e Downloads:** ligue ou desligue no menu do fundo da dock.
- **Área de trabalho:** o último botão, ao lado do relógio, minimiza tudo; de novo, traz de volta.
- **Launchpad:** arraste um aplicativo sobre outro para criar uma pasta. A busca aceita os atalhos de texto de sempre (Ctrl+A, C, X, V, Z).
- **Grupos:** botão direito numa pasta do launchpad, **Fixar na Doca**: um ícone que abre todos os programas dela.
- **Prévias:** pare numa miniatura para ver a janela no tamanho dela. O botão direito na miniatura encaixa a janela
  na metade esquerda ou direita, a maximiza ou a leva ao outro monitor.
- **Alt+Tab:** com o Alt apertado, Tab e as setas andam, digitar filtra pelo título ou programa, Delete fecha a janela e Esc
  desiste. Dá para devolver ao Windows em **Configurações…**.
- **Wi-Fi e Bluetooth:** no painel de controles, ligue, desligue e conecte a redes conhecidas e a fones e caixas já pareados. O Wi-Fi da barra do relógio já abre a lista de redes.
- **Volume na barra:** clique no som para arrastar o volume ali mesmo, de novo para tirar o som, ou gire a roda em cima dele.
  Rede nova com senha abre a janela do Windows: a Doca nunca vê senhas.
- **Timer:** botão direito no relógio, de 5 minutos a 1 hora, **Outro tempo…** (ex.: `12`, `1h30`, `90s`), pomodoro (25 de foco e 5 de descanso) ou pela busca do launchpad (`timer 15`). Clique nele para pausar.
- **Aparência:** em **Configurações…**, tema, tamanho, transparência e cor do vidro (inclusive pela **Capa da música**), cantos e zoom: em onda ou só no ícone sob o mouse, e quanto ele cresce.
- **Janela maximizada:** em **Comportamento**, usa a tela toda, com a dock por cima, ou vai só até a dock.
- **Música:** o que está tocando aparece ao lado do relógio, com capa, pausar e próxima; no painel de controles o cartão acompanha a cor da capa, e há também controle e troca de microfone ao lado do som.

## Voltar para a barra do Windows

Desinstale em **Configurações > Aplicativos**, ou só feche a Doca pelo menu do botão direito. Se algo der
errado e a barra não voltar, abra o Executar (Win+R) ou o Gerenciador de Tarefas (Ctrl+Shift+Esc) e rode:

    cmd /c "taskkill /f /im doca.exe & taskkill /f /im explorer.exe & start explorer.exe"

## O que fica no computador

- `%LOCALAPPDATA%\Programs\Doca`: o programa.
- `%LOCALAPPDATA%\Doca`: preferências, fixados e ícones. A desinstalação apaga.
- Os copiados ficam só na memória, somem em 8 horas ou ao fechar, e o que os gerenciadores de senha marcam
  como secreto não é guardado.

## Compilar

Rust com o alvo `x86_64-pc-windows-gnullvm`, o llvm-mingw no PATH e o Inno Setup 6.

    cargo test --workspace
    cargo build --release
    ISCC instalador\doca.iss

O instalador sai em `target\instalador`. A versão está em `Cargo.toml` e em `instalador\doca.iss`.
Quem tem a chave publica com `bash instalador/publicar.sh notas.md`.

## Créditos

`compose`, `motion` e `shapes` vêm do [Smooth](https://github.com/fursonek/smooth) (MIT ou Apache-2.0). A técnica
da bandeja é a do [ManagedShell](https://github.com/cairoshell/ManagedShell) (Apache-2.0). Os textos das licenças
estão em `instalador/LICENCAS.txt`.
