<div align="center">

<img src="docs/media/icon.png" width="112" alt="Ícone da Doca">

# Doca

**Seu Windows, melhorado.**

Uma dock de vidro no lugar da barra de tarefas do Windows 11, com launchpad, painel de controles<br>e um Alt+Tab com busca. Sem administrador, sem conta e sem telemetria.

[![Release](https://img.shields.io/github/v/release/caionunespn/doca?style=flat-square&color=4f7cff)](https://github.com/caionunespn/doca/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/caionunespn/doca/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/caionunespn/doca/actions/workflows/ci.yml)
[![Windows 11](https://img.shields.io/badge/Windows-11%20x64-0078d4?style=flat-square)](#instalar)
[![Rust](https://img.shields.io/badge/Rust-100%25-b7410e?style=flat-square)](#compilar)
[![MIT](https://img.shields.io/badge/licen%C3%A7a-MIT-3fb950?style=flat-square)](LICENSE)

[English](README.md) · **Português**

### [⬇&nbsp; Baixar para Windows 11](https://github.com/caionunespn/doca/releases/latest)

[Instalar](#instalar) · [Recursos](#recursos) · [Privacidade](#privacidade-e-segurança) · [Compilar](#compilar)

<br>

<a href="docs/media/doca.mp4"><img src="docs/media/demo.webp" width="100%" alt="A barra do Windows vira a Doca; depois, o launchpad, o painel, os temas e as barras juntas"></a>

<sub>▶ <a href="docs/media/doca.mp4">Ver o vídeo completo</a> (1 min, com som, textos em inglês). É uma recriação fiel da Doca; os aplicativos, músicas e janelas são inventados.</sub>

</div>

## Recursos

<table>
<tr>
<td width="50%" valign="top">
<img src="docs/media/dock.webp" width="100%" alt="Uma dock que acompanha o mouse">
<h3>Uma dock que acompanha o mouse</h3>
Os ícones crescem em onda sob o ponteiro, mostram avisos e progresso, e recebem os arquivos que você soltar.
</td>
<td width="50%" valign="top">
<img src="docs/media/windows.webp" width="100%" alt="Espie qualquer janela">
<h3>Espie qualquer janela</h3>
Pare numa prévia para ver a janela no tamanho real. Com o botão direito, encaixe, maximize ou leve a outro monitor.
</td>
</tr>
<tr>
<td width="50%" valign="top">
<img src="docs/media/launchpad.webp" width="100%" alt="Todo aplicativo a um clique">
<h3>Todo aplicativo a um clique</h3>
Aperte a tecla Windows. Busque aplicativos, arquivos, configurações e contas, e solte um app sobre outro para criar uma pasta.
</td>
<td width="50%" valign="top">
<img src="docs/media/panel.webp" width="100%" alt="Todos os controles num painel">
<h3>Todos os controles num painel</h3>
Música, Wi-Fi, Bluetooth, brilho, microfone, notificações, bandeja e o volume de cada programa.
</td>
</tr>
<tr>
<td width="50%" valign="top">
<img src="docs/media/alt-tab.webp" width="100%" alt="Alt+Tab com busca">
<h3>Alt+Tab com busca</h3>
Janelas ao vivo. Com o Alt apertado, digite para filtrar pelo título ou programa.
</td>
<td width="50%" valign="top">
<img src="docs/media/appearance.webp" width="100%" alt="Do seu jeito">
<h3>Do seu jeito</h3>
Claro ou escuro, vidro transparente ou fosco, cantos, tamanho, zoom e uma cor que pode seguir a capa da música.
</td>
</tr>
<tr>
<td width="50%" valign="top">
<img src="docs/media/position.webp" width="100%" alt="Onde você quiser">
<h3>Onde você quiser</h3>
Arraste a dock e a barra do relógio para onde quiser, cada uma deitada ou em pé.
</td>
<td width="50%" valign="top">
<img src="docs/media/join.webp" width="100%" alt="Ou junte as duas barras">
<h3>Ou junte as duas barras</h3>
Encoste a barra do relógio na dos ícones e as duas viram uma só, do lado que você preferir.
</td>
</tr>
</table>

### Temas e widgets

<a href="https://github.com/caionunespn/doca-loja"><img src="docs/media/store.webp" width="100%" alt="Seis temas da loja, cada um com um widget vestido com ele"></a>

Clique com o botão direito num espaço vazio da Doca e escolha **Loja…**

- **Temas.** Cores, fonte, cantos, ícones e papel de parede de uma vez. **Testar** veste a Doca na hora; **Voltar** devolve tudo como estava, inclusive o seu papel de parede.
- **Widgets.** Relógio, calendário, música, bateria, uso do PC, notas e outros, cada um compacto ou completo, sobre a mesa ou acima das janelas. Encoste um no outro, ou na dock, e eles andam juntos.
- **Sem repetir.** O que um widget já mostra pode sair da barra. Você escolhe.
- **Faça o seu.** Transforme o seu visual num tema ou escreva um widget, e mande para a loja. [Veja como](docs/CREATE.pt-BR.md).

### Mais que uma barra

- **Espaços.** Com o botão direito na dock, salve as janelas abertas, o lugar de cada uma e o monitor. Um clique abre os programas de novo e põe tudo de volta.
- **Captura à mão.** Ela espera alguns segundos junto da dock: arraste para uma conversa ou copie o texto que está nela.
- **Volume no ícone.** Gire a roda do mouse sobre um programa para mudar só o som dele.
- **Janela flutuante.** Com o botão direito numa prévia, a janela fica ao vivo num canto da tela enquanto você faz outra coisa.
- **Quem está pesando.** Clique no uso do processador para ver os programas que mais consomem, e acalme ou feche um deles.
- **Quem está ouvindo.** A barra do relógio mostra qual programa usa o microfone ou a câmera. Um clique cala o microfone.
- **Direto à tarefa.** O botão direito num programa traz os atalhos dele, como uma nova janela anônima.
- **Arraste a prévia.** Puxe uma janela da prévia para qualquer ponto, borda ou monitor.
- **Toque pela prévia.** Os botões que o programa põe na miniatura, como tocar e pausar, também estão ali.
- **Áreas de trabalho virtuais.** Com mais de uma, a barra do relógio mostra todas. Clique para escolher, criar ou fechar uma, ou gire a roda do mouse para trocar.
- **Na hora certa.** Um cartão junto da dock oferece abrir o download que terminou, abrir ou ejetar o pendrive e copiar o código de acesso.
- **Pequenas ferramentas.** Pegue uma cor da tela, ou transforme um link copiado em QR code para o celular.

A Doca fala português, inglês, espanhol, francês, alemão, japonês, chinês simplificado e coreano. Ela segue o Windows, e dá para escolher outra língua nas configurações. Também funciona com leitor de tela, com os temas de contraste do Windows e com toque.

E mais: troca do idioma do teclado, histórico do que você copiou só na memória, timer e pomodoro, arquivos recentes, grupos de aplicativos, Lixeira e Downloads na dock, cópia das suas configurações, e barras que encolhem ou somem quando não estão em uso.

## Instalar

1. Baixe o `Doca-Setup-<versão>.exe` em [Releases](https://github.com/caionunespn/doca/releases/latest). Precisa de Windows 11 de 64 bits (x64).
2. Abra. Não há nada para configurar, e a barra do Windows volta se você sair ou desinstalar.

> [!IMPORTANT]
> O SmartScreen pode mostrar **"O Windows protegeu o computador"**, porque o instalador ainda não tem um certificado pago de assinatura. Escolha **Mais informações** e depois **Executar assim mesmo**. Se preferir, [compile você mesmo](#compilar).

Versões novas aparecem como uma seta ao lado do relógio e só instalam quando você clica em **Atualizar**.

## Atalhos

| Teclas | O que faz |
|---|---|
| <kbd>Win</kbd> ou <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Espaço</kbd> | Launchpad |
| <kbd>Alt</kbd>+<kbd>Tab</kbd> | As janelas abertas, ao vivo |
| <kbd>Win</kbd>+<kbd>1</kbd> a <kbd>9</kbd> | O programa naquele lugar da dock |
| <kbd>Win</kbd>+<kbd>Alt</kbd>+<kbd>V</kbd> | Copiados |

<details>
<summary><b>Dicas e detalhes</b></summary>
<br>

- **Mover e mudar o tamanho:** arraste os pontinhos à esquerda do primeiro ícone para mover; arraste as pontas ou o separador para mudar o tamanho. A barra do relógio tem os seus pontinhos. Dá para escondê-los em **Configurações → Posição**.
- **Configurações:** botão direito no fundo da dock, **Configurações…**. Cada mudança vale na hora, e **Geral → Restaurar** volta tudo ao começo.
- **Ícones:** arraste para mudar de lugar. Um programa aberto, arrastado para o meio dos fixados, fica fixado. O botão direito mostra os arquivos recentes.
- **Arquivos:** solte num programa para abrir, numa pasta para mover ou na Lixeira.
- **Grupos:** botão direito numa pasta do launchpad, **Fixar na Doca**: um ícone que abre todos os programas dela.
- **Volume:** clique no som e arraste, clique de novo para tirar o som, ou gire a roda em cima dele.
- **Timer:** botão direito no relógio, ou digite `timer 15` no launchpad.
- **Alt+Tab:** Delete fecha a janela e Esc desiste. Dá para devolvê-lo ao Windows nas configurações.

</details>

<details>
<summary><b>A barra do Windows não voltou</b></summary>
<br>

Desinstale a Doca em **Configurações > Aplicativos**, ou saia dela pelo menu do botão direito. Se a barra ainda não aparecer, abra o Executar (<kbd>Win</kbd>+<kbd>R</kbd>) ou o Gerenciador de Tarefas (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Esc</kbd>) e rode:

```bat
cmd /c "taskkill /f /im doca.exe & taskkill /f /im explorer.exe & start explorer.exe"
```

</details>

## Leve no seu computador

| Doca 0.12.0 | |
| --- | --- |
| Memória, parada | 44 MB |
| Processador, parada | cerca de 0,25% de um núcleo |
| Tamanho do programa | 4 MB |
| Dock pronta | 30 ms |
| Launchpad pronto, com 120 aplicativos | 46 ms |

Medido num Intel Core i5-11400H com 16 GB e Windows 11, com um monitor. Os dois últimos são o tempo que a Doca leva para preparar a janela, e não até ela aparecer no monitor. Meça no seu com o [`benchmark.ps1`](docs/benchmark.ps1).

## Privacidade e segurança

- **Sem telemetria, sem conta e sem anúncios.** A Doca só usa a internet para perguntar ao GitHub, ao abrir e uma vez por dia, se há versão nova. Dá para desligar. A loja só consulta o GitHub quando você a abre. O GitHub vê o que toda conexão mostra, como o seu endereço IP.
- **Atualizações assinadas.** A Doca recusa a que não tiver a assinatura de uma chave que fica fora do GitHub.
- **Um tema ou widget é só dados.** Não tem código, não usa a internet e não vê suas janelas, arquivos, notificações ou copiados. A Doca só aceita os que estão no catálogo assinado, ou um arquivo `.doca` que você mesmo abrir.
- **Os copiados ficam só na memória.** Somem em 8 horas ou ao fechar, e o que os gerenciadores de senha marcam como secreto nunca é guardado. Quem lê o texto das capturas é o Windows, no seu computador.
- **O aviso com o código de acesso vem desligado.** Ligado, a Doca lê o texto das notificações para achar o código, só na memória, e o copia apenas quando você clica.
- **Ela não vê a senha do seu Wi-Fi:** uma rede nova abre a janela do Windows.
- **Sem administrador** e sem código injetado em outros programas.

No disco: o programa em `%LOCALAPPDATA%\Programs\Doca`, e as preferências, os fixados, os espaços, os ícones, os temas, os widgets e as notas em `%LOCALAPPDATA%\Doca`. A desinstalação apaga os dois. Um espaço guarda os programas e o lugar das janelas, nunca os títulos nem os arquivos abertos.

Achou um problema de segurança? [Conte em particular](https://github.com/caionunespn/doca/security/advisories/new).

Como as versões são geradas e assinadas: [Builds and signatures](docs/CODE_SIGNING.md) (em inglês).

## Compilar

Rust, com as ferramentas de C++ do Visual Studio ou o llvm-mingw, e o Inno Setup 6.

```sh
cargo test --workspace
cargo build --release
ISCC installer\doca.iss
```

O instalador sai em `target\installer`. A versão está em `Cargo.toml` e em `installer\doca.iss`, e o GitHub compila as versões publicadas. Ideias e problemas são bem-vindos em [Issues](https://github.com/caionunespn/doca/issues).

Quer ajudar com o código? Comece por [Como contribuir](CONTRIBUTING.pt-BR.md) e [Como a Doca funciona](docs/ARCHITECTURE.pt-BR.md).

## Créditos

Criada por **Caio Nunes**, sob a [licença MIT](LICENSE).

- `compose`, `motion` e `shapes` vêm do [Smooth](https://github.com/fursonek/smooth) (MIT ou Apache-2.0), e a técnica da bandeja, do [ManagedShell](https://github.com/cairoshell/ManagedShell) (Apache-2.0). Os textos das licenças estão em [`installer/LICENSES.txt`](installer/LICENSES.txt).
- A fonte dos temas de terminal é a [VT323](https://github.com/phoikoi/VT323), de Peter Hull (OFL 1.1).
- Vídeo: música ["Future Bass - Stellar Echo"](https://freemusicarchive.org/music/aurosonmusic/single/future-bass-stellar-echo/), de AurosonMusic ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)), editada; sons de Kenney e Joseph Sardin (CC0). O papel de parede e os ícones do Windows são da Microsoft.

<sub>A Doca é um projeto independente, sem ligação com a Microsoft.</sub>
