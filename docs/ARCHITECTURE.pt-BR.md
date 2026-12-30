# Como a Doca funciona

[English](ARCHITECTURE.md)

A Doca é um programa só, feito de crates pequenas. O Explorer continua rodando: a Doca esconde a barra dele e põe as próprias janelas no lugar.

```mermaid
flowchart LR
    subgraph vigias [Outras threads]
        W["windows, status, controls, notices, search, update"]
    end
    subgraph ui [Thread da interface]
        Q[("Fila de eventos")] --> D["doca: State"]
        D --> V["dock, launchpad, panel, clipboard"]
    end
    W -- Event --> Q
    V -- "…Action" --> Q
    V --> C["compose, motion, shapes"]
    G["processo guarda"] -. "devolve a barra" .-> T["Barra do Windows"]
```

## O laço

`crates/doca/src/main.rs` tem um laço de mensagens. Tudo que acontece vira um `Event` numa fila só: uma janela abriu, o volume mudou, alguém clicou num ícone. O laço trata um por vez, muda o `State` e diz às janelas o que mostrar.

As partes visíveis não se conhecem. A dock, por exemplo, recebe uma lista de itens e conta o que a pessoa fez com um `DockAction`. Os tipos que elas trocam ficam em `types`, que não tem nada de Windows.

## As crates

| Crate | O que faz |
| --- | --- |
| `doca` | Junta as partes: laço de eventos, estado, arquivo de configurações, início |
| `types` | Os tipos que as partes trocam, sem nada de Windows |
| `dock` | A dock, a ilha do relógio, as Configurações e a troca de janelas |
| `launchpad` | Tela cheia de aplicativos, com pastas e busca |
| `panel` | Painel de vidro: controles, segundo plano e avisos |
| `clipboard` | Histórico do que foi copiado e a última captura de tela, só na memória |
| `apps` | Programas instalados: lista, ícones, abertura, arquivos recentes, tarefas de cada programa |
| `windows` | Janelas abertas: lista, ações, aviso de mudanças e a volta de cada uma ao lugar |
| `taskbar` | Esconde a barra do Windows e sempre a devolve |
| `tray` | Ícones dos programas em segundo plano |
| `hotkeys` | O gancho de teclado, para a tecla Windows e o Alt+Tab |
| `controls` | Volume por programa, brilho, música, Wi-Fi e Bluetooth |
| `status` | Hora, rede, bateria, volume, idioma do teclado, e microfone e câmera em uso |
| `notices` | As notificações do Windows |
| `search` | Contas, Configurações e arquivos, tudo local |
| `access` | O que o leitor de tela ouve em cada janela, e o dedo na tela |
| `i18n` | Os textos da interface em cada língua; `t("…")` acha um pelo texto em português |
| `update` | Acha, confere e instala versões novas; a única na internet |
| `compose`, `motion`, `shapes` | Desenho, molas e cores, do [Smooth](https://github.com/fursonek/smooth), sob MIT ou Apache-2.0 |

## O desenho

Cada pedaço de vidro é uma camada do compositor do Windows (`Windows.UI.Composition`), que o move e desfoca sem a nossa ajuda. O Direct2D pinta dentro da camada só quando o conteúdo muda. Por isso a dock anima gastando pouco processador.

Como o Windows só enxerga uma janela pintada à mão, cada uma conta suas partes à crate `access` numa função `heard`. O que o leitor de tela pede volta como um clique no meio da parte. Num tema de contraste, `contrast` lê as cores do Windows e a paleta inteira passa a usá-las.

Com os efeitos de transparência do Windows desligados não há desfoque ao vivo, então cada janela usa uma cópia borrada do papel de parede (`wallpaper.rs`).

## Devolver a barra

É a promessa mais importante do código:

1. Antes de esconder a barra, `taskbar` anota em disco como ela estava.
2. Um segundo processo, aberto com `--guarda`, espera o principal acabar, seja por que motivo for, e devolve a barra.
3. Se nem isso der certo, a próxima abertura vê a anotação e devolve a barra antes de tudo.

É por isso que o Gerenciador de Tarefas mostra dois `doca.exe`.

## Área de transferência

Só `clipboard` lê a área de transferência. Ela respeita as marcas que os gerenciadores de senha usam para excluir segredos, guarda tudo na memória, apaga os bytes ao soltar e esconde a própria janela das gravações de tela.

## Atualizações

Cada versão tem um `atualizacao.txt` com a versão, o tamanho e o SHA-256 do instalador, assinado com uma chave que nunca vai para o GitHub. `update` confere a assinatura, recusa versões antigas e mantém o arquivo baixado travado entre conferir e executar.

## Onde as coisas ficam

| O quê | Onde |
| --- | --- |
| Programa | `%LOCALAPPDATA%\Programs\Doca` |
| Configurações, fixados e pastas | `%LOCALAPPDATA%\Doca\config.json` |
| Cópia dos ícones | `%LOCALAPPDATA%\Doca\icones` |
