# Criar temas e widgets

[English](CREATE.md) · **Português**

Um item da loja é só dados: um arquivo JSON e, nos temas, imagens. Os nomes dos campos são em inglês, e as tabelas dizem o que cada um é. Não existe código dentro dele, e o que não está nesta página um item não consegue pedir.

## O caminho mais curto

- **Tema:** deixe a Doca do jeito que você gosta, abra **Loja → Criar → Salvar meu visual como tema…** e dê um nome. Seu papel de parede não vai junto.
- **Widget:** abra **Loja → Criar → Novo widget**. A Doca cria um rascunho em Documentos, abre no Bloco de Notas e mostra o widget na tela. Cada vez que você salva o arquivo, ele muda. Se algo estiver errado, a loja diz o quê.

Os dois viram um arquivo `.doca`, que qualquer pessoa com a Doca abre com dois cliques. Para aparecer na loja, veja [Enviar](#enviar).

## O arquivo

Na pasta de um item, o `item.json` tem duas partes: `item`, igual para todos, e `content`, com um `theme` ou um `widget`.

| Campo de `item` | O que é |
|---|---|
| `id` | De 3 a 40 letras minúsculas sem acento, números ou `-`. É o nome da pasta e não muda mais |
| `version` | Começa em 1 e sobe a cada mudança |
| `name`, `author` | Até 40 letras |
| `description` | Uma frase, até 140 letras |
| `license` | `CC0-1.0`, `CC-BY-4.0` ou `MIT` |
| `min_doca` | A Doca mais antiga que entende o item: `0.15.0` |

Um campo com nome errado é recusado, e não ignorado.

## Tema

```json
{
  "item": {
    "id": "fim-de-tarde",
    "version": 1,
    "name": "Fim de tarde",
    "author": "Seu nome",
    "description": "Madeira escura e luz baixa",
    "license": "CC0-1.0",
    "min_doca": "0.15.0"
  },
  "content": {
    "theme": {
      "mode": "dark",
      "glass": "frosted",
      "corners": "normal",
      "zoom": "wave",
      "magnify": 60,
      "accent": "#e0a458",
      "tint": ["#1b1410", "#2a1a12"],
      "tint_strength": 45,
      "font": "serif",
      "texture": "smooth",
      "wallpaper": "wallpaper.jpg",
      "icons": { "explorer.exe": "folder.png" }
    }
  }
}
```

| Campo | Valores |
|---|---|
| `mode` | `auto`, `light`, `dark` |
| `glass` | `clear`, `normal`, `frosted` |
| `corners` | `square`, `normal`, `round` |
| `zoom` | `wave` (os vizinhos crescem junto) ou `single` (só o que está sob o mouse) |
| `magnify` | De 0 a 90, em porcentagem |
| `accent` | A cor dos botões e do que está ligado, `#rrggbb` |
| `tint` | Nenhuma, uma ou duas cores que tingem o vidro |
| `tint_strength` | De 0 a 60, em porcentagem |
| `font` | `default`, `mono`, `serif`, `technical`, `terminal` |
| `texture` | `smooth` ou `dots` |
| `wallpaper` | O nome da imagem do papel de parede. Pode faltar |
| `icons` | Do programa para uma imagem. O programa é o nome do arquivo (`explorer.exe`) ou o id de um app da Microsoft Store, em letras minúsculas |

Não há cor de texto: a Doca escolhe a que dá para ler sobre as suas cores. O tema de contraste do Windows sempre vence.

**Imagens:** PNG ou JPEG, com nome em minúsculas, sem acento nem espaço. Papel de parede até 3840×2160; ícones até 512×512, de preferência com fundo transparente. Até 64 ícones, para até 200 programas, e o item inteiro até 8 MB. Uma imagem que ninguém usa é recusada.

## Widget

```json
{
  "item": {
    "id": "meu-painel",
    "version": 1,
    "name": "Meu painel",
    "author": "Seu nome",
    "description": "A hora e a carga do computador",
    "license": "CC0-1.0",
    "min_doca": "0.15.0"
  },
  "content": {
    "widget": {
      "options": [{ "id": "memory", "name": "Mostrar a memória", "on": true }],
      "compact": {
        "size": "tiny",
        "root": { "type": "text", "value": "{time}", "size": 40, "bold": true }
      },
      "full": {
        "size": "medium",
        "root": {
          "type": "column",
          "gap": 6,
          "items": [
            { "type": "text", "value": "{time}", "size": 48, "bold": true },
            { "type": "text", "value": "{date}", "color": "dim" },
            { "type": "space" },
            {
              "type": "row",
              "gap": 8,
              "items": [
                { "type": "icon", "name": "cpu", "color": "accent" },
                { "type": "bar", "value": "cpu" }
              ]
            },
            { "type": "if", "option": "memory", "items": [{ "type": "bar", "value": "memory" }] }
          ]
        }
      }
    }
  }
}
```

Todo widget tem duas formas, `compact` e `full`, e a pessoa escolhe. Cada uma tem um `size` e uma `root`, a peça que contém as outras.

| `size` | Largura × altura |
|---|---|
| `tiny` | 150 × 67 |
| `strip` | 316 × 67 |
| `small` | 150 × 150 |
| `medium` | 316 × 150 |
| `large` | 316 × 316 |

O widget também pode ficar em pé. Sozinha, a Doca troca linhas por colunas; se o resultado não agradar, descreva essa forma em `upright`, do lado de `root`.

### Peças

| `type` | Campos | O que faz |
|---|---|---|
| `column`, `row` | `items`, `gap` | Uma peça depois da outra, com `gap` pixels entre elas |
| `stack` | `items` | Uma peça sobre a outra |
| `space` | | Ocupa o que sobrar |
| `text` | `value`, `size` (8 a 100), `bold`, `color` | Uma linha de texto, com dados entre chaves: `"{time} · {day}"` |
| `icon` | `name`, `size`, `color` | `clock`, `calendar`, `music`, `battery`, `cpu`, `memory`, `note` |
| `bar`, `ring` | `value` | Um nível: `battery`, `cpu`, `memory`, `music.position` |
| `chart` | `values` | O último minuto de um a três níveis |
| `month` | `monday` | O calendário do mês; `monday` faz a semana começar na segunda-feira |
| `cover` | | A capa do que está tocando |
| `button` | `action` | `music.play`, `music.previous`, `music.next` |
| `devices` | | A bateria dos aparelhos Bluetooth |
| `notes` | | Um papel para escrever |
| `if` | `option`, `items`, `else` | Mostra `items` com a opção ligada e `else` com ela desligada |

`color` é `text`, `dim` ou `accent`. As cores vêm do tema de quem usa. Até 64 peças, em até 8 níveis.

### Dados

| Entre chaves | Exemplo |
|---|---|
| `time` | 14:32 |
| `date` | quinta-feira, 31 de dezembro |
| `day`, `weekday`, `month` | 31, quinta-feira, dezembro |
| `battery`, `charging` | A carga e se está na tomada |
| `cpu`, `memory` | 12%, 46% |
| `music.title`, `music.artist`, `music.position` | O que está tocando |

Janelas, notificações, área de transferência e arquivos ficam de fora de propósito.

### Opções

Até quatro em `options`, cada uma com `id`, `name` e `on`. Aparecem no menu do widget. Use com a peça `if`.

## Enviar

1. Junte `item.json` e as imagens numa pasta com o nome do `id`. O README do repositório da loja mostra como tirar essa pasta de um `.doca`.
2. Abra um pull request no repositório da loja com a pasta dentro de `items/`.
3. A conferência automática diz se falta algo. Uma pessoa olha o item antes de ele entrar.

Só envie o que é seu ou o que a licença deixa redistribuir. Nada de logotipo de outra empresa nos ícones.
