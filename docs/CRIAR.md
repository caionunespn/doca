# Making themes and widgets

**English** · [Português](CRIAR.pt-BR.md)

A store item is only data: a JSON file and, for themes, pictures. There is no code in it, and what isn't on this page an item can't ask for. The field names are in Portuguese, the language Doca was written in; the tables below say what each one is.

## The shortest way

- **Theme:** set Doca up the way you like it, open **Store → Create → Save my look as a theme…** and name it. Your wallpaper doesn't go along.
- **Widget:** open **Store → Create → New widget**. Doca makes a draft in Documents, opens it in Notepad and puts the widget on the screen. It changes each time you save the file. When something is wrong, the store says what.

Both become a `.doca` file, which anyone with Doca opens with a double click. To have it in the store, see [Sending it](#sending-it).

## The file

In an item's folder, `item.json` has two parts: `item`, the same for all, and `conteudo` (content), with a `tema` (theme) or a `widget`.

| Field of `item` | What it is |
|---|---|
| `id` | 3 to 40 lowercase letters, digits or `-`. It names the folder and never changes |
| `versao` | Version: starts at 1 and goes up with each change |
| `nome`, `autor` | Name and author, up to 40 characters |
| `descricao` | One sentence, up to 140 characters |
| `licenca` | `CC0-1.0`, `CC-BY-4.0` or `MIT` |
| `doca_minima` | The oldest Doca that understands the item: `0.15.0` |

A misspelt field is refused, not ignored.

## Theme

```json
{
  "item": {
    "id": "late-afternoon",
    "versao": 1,
    "nome": "Late afternoon",
    "autor": "Your name",
    "descricao": "Dark wood and low light",
    "licenca": "CC0-1.0",
    "doca_minima": "0.15.0"
  },
  "conteudo": {
    "tema": {
      "claro_escuro": "Escuro",
      "vidro": "Fosco",
      "cantos": "Normais",
      "zoom": "Onda",
      "lupa": 60,
      "destaque": "#e0a458",
      "tinta": ["#1b1410", "#2a1a12"],
      "forca_da_tinta": 45,
      "fonte": "serifa",
      "textura": "lisa",
      "papel": "wallpaper.jpg",
      "icones": { "explorer.exe": "folder.png" }
    }
  }
}
```

| Field | Values |
|---|---|
| `claro_escuro` | Light or dark: `Automatico`, `Claro` (light), `Escuro` (dark) |
| `vidro` | Glass: `Transparente`, `Normal`, `Fosco` (frosted) |
| `cantos` | Corners: `Retos` (square), `Normais`, `Redondos` (round) |
| `zoom` | `Onda` (the neighbors grow too) or `Icone` (only the one under the mouse) |
| `lupa` | How much icons grow, 0 to 90 percent |
| `destaque` | The accent color, for buttons and what is on, `#rrggbb` |
| `tinta` | No, one or two colors that tint the glass |
| `forca_da_tinta` | How strong the tint is, 0 to 60 percent |
| `fonte` | Font: `padrao` (standard), `mono`, `serifa`, `tecnica` (technical), `terminal` |
| `textura` | `lisa` (smooth) or `pontos` (dots) |
| `papel` | The name of the wallpaper picture. May be left out |
| `icones` | From a program to a picture. The program is its file name (`explorer.exe`) or a Microsoft Store app's id, in lowercase |

There is no text color: Doca picks one that can be read over yours. The Windows contrast theme always wins.

**Pictures:** PNG or JPEG, with lowercase names without spaces. Wallpaper up to 3840×2160; icons up to 512×512, best with a transparent background. Up to 64 icons, for up to 200 programs, and 8 MB for the whole item. A picture nobody uses is refused.

## Widget

```json
{
  "item": {
    "id": "my-panel",
    "versao": 1,
    "nome": "My panel",
    "autor": "Your name",
    "descricao": "The time and the load of the computer",
    "licenca": "CC0-1.0",
    "doca_minima": "0.15.0"
  },
  "conteudo": {
    "widget": {
      "opcoes": [{ "id": "memoria", "nome": "Show memory", "ligada": true }],
      "compacta": {
        "tamanho": "F",
        "raiz": { "tipo": "texto", "valor": "{hora}", "corpo": 40, "forte": true }
      },
      "completa": {
        "tamanho": "M",
        "raiz": {
          "tipo": "coluna",
          "vao": 6,
          "itens": [
            { "tipo": "texto", "valor": "{hora}", "corpo": 48, "forte": true },
            { "tipo": "texto", "valor": "{data}", "cor": "suave" },
            { "tipo": "espaco" },
            {
              "tipo": "linha",
              "vao": 8,
              "itens": [
                { "tipo": "icone", "nome": "processador", "cor": "destaque" },
                { "tipo": "barra", "dado": "processador" }
              ]
            },
            { "tipo": "se", "opcao": "memoria", "itens": [{ "tipo": "barra", "dado": "memoria" }] }
          ]
        }
      }
    }
  }
}
```

Every widget has two forms, `compacta` (compact) and `completa` (full), and the person chooses. Each has a `tamanho` (size) and a `raiz` (root), the piece that holds the others.

| `tamanho` | Width × height |
|---|---|
| `F` | 150 × 67 |
| `L` | 316 × 67 |
| `P` | 150 × 150 |
| `M` | 316 × 150 |
| `G` | 316 × 316 |

The widget can also stand upright. Doca swaps rows for columns by itself; if you don't like the result, describe that form in `em_pe`, next to `raiz`.

### Pieces

| `tipo` | Fields | What it does |
|---|---|---|
| `coluna`, `linha` | `itens`, `vao` | Column and row: one piece after another, `vao` pixels apart |
| `pilha` | `itens` | Stack: one piece over another |
| `espaco` | | Space: takes what is left over |
| `texto` | `valor`, `corpo` (8 to 100), `forte`, `cor` | A line of text, its size, bold and color, with data between braces: `"{hora} · {dia}"` |
| `icone` | `nome`, `corpo`, `cor` | `relogio` (clock), `calendario`, `musica`, `bateria`, `processador`, `memoria`, `nota` |
| `barra`, `anel` | `dado` | Bar and ring, for a level: `bateria`, `processador`, `memoria`, `musica.posicao` |
| `grafico` | `dados` | Chart: the last minute of one to three levels |
| `mes` | `segunda` | The month; `segunda` starts the week on Monday |
| `capa` | | The cover of what is playing |
| `botao` | `acao` | Button: `musica.tocar` (play), `musica.voltar` (back), `musica.avancar` (forward) |
| `aparelhos` | | The battery of Bluetooth devices |
| `notas` | | A piece of paper to write on |
| `se` | `opcao`, `itens`, `senao` | If: shows `itens` with the option on and `senao` with it off |

`cor` is `texto` (text), `suave` (dim) or `destaque` (accent). The colors come from the theme of whoever uses it. Up to 64 pieces, 8 levels deep.

### Data

| Between braces | Example |
|---|---|
| `hora` | The time, 14:32 |
| `data` | The date, Thursday, December 31 |
| `dia`, `semana`, `mes` | Day, weekday and month: 31, Thursday, December |
| `bateria`, `carregando` | The charge, and whether it is plugged in |
| `processador`, `memoria` | Processor and memory: 12%, 46% |
| `musica.titulo`, `musica.artista`, `musica.posicao` | Title, artist and position of what is playing |

Windows, notifications, the clipboard and files are left out on purpose.

### Options

Up to four in `opcoes`, each with an `id`, a `nome` (name) and `ligada` (on). They show up in the widget's menu. Use them with the `se` piece.

## Sending it

1. Put `item.json` and the pictures in a folder named after the `id`. The store repository's README shows how to get that folder from a `.doca`.
2. Open a pull request in the store's repository with the folder inside `itens/`.
3. The automatic check says if something is missing. A person looks at the item before it goes in.

Only send what is yours or what its license lets you pass on. No logos of other companies in the icons.
