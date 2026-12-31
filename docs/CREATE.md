# Making themes and widgets

**English** · [Português](CREATE.pt-BR.md)

A store item is only data: a JSON file and, for themes, pictures. There is no code in it, and what isn't on this page an item can't ask for.

## The shortest way

- **Theme:** set Doca up the way you like it, open **Store → Create → Save my look as a theme…** and name it. Your wallpaper doesn't go along.
- **Widget:** open **Store → Create → New widget**. Doca makes a draft in Documents, opens it in Notepad and puts the widget on the screen. It changes each time you save the file. When something is wrong, the store says what.

Both become a `.doca` file, which anyone with Doca opens with a double click. To have it in the store, see [Sending it](#sending-it).

## The file

In an item's folder, `item.json` has two parts: `item`, the same for all, and `content`, with a `theme` or a `widget`.

| Field of `item` | What it is |
|---|---|
| `id` | 3 to 40 lowercase letters, digits or `-`. It names the folder and never changes |
| `version` | Starts at 1 and goes up with each change |
| `name`, `author` | Up to 40 characters |
| `description` | One sentence, up to 140 characters |
| `license` | `CC0-1.0`, `CC-BY-4.0` or `MIT` |
| `min_doca` | The oldest Doca that understands the item: `0.15.0` |

A misspelt field is refused, not ignored.

## Theme

```json
{
  "item": {
    "id": "late-afternoon",
    "version": 1,
    "name": "Late afternoon",
    "author": "Your name",
    "description": "Dark wood and low light",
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

| Field | Values |
|---|---|
| `mode` | `auto` (follows Windows), `light`, `dark` |
| `glass` | `clear`, `normal`, `frosted` |
| `corners` | `square`, `normal`, `round` |
| `zoom` | `wave` (the neighbors grow too) or `single` (only the one under the mouse) |
| `magnify` | How much icons grow, 0 to 90 percent |
| `accent` | The accent color, for buttons and what is on, `#rrggbb` |
| `tint` | No, one or two colors that tint the glass |
| `tint_strength` | How strong the tint is, 0 to 60 percent |
| `font` | `default`, `mono`, `serif`, `technical`, `terminal` |
| `texture` | `smooth` or `dots` |
| `wallpaper` | The name of the wallpaper picture. May be left out |
| `icons` | From a program to a picture. The program is its file name (`explorer.exe`) or a Microsoft Store app's id, in lowercase |

There is no text color: Doca picks one that can be read over yours. The Windows contrast theme always wins.

**Pictures:** PNG or JPEG, with lowercase names without spaces. Wallpaper up to 3840×2160; icons up to 512×512, best with a transparent background. Up to 64 icons, for up to 200 programs, and 8 MB for the whole item. A picture nobody uses is refused.

## Widget

```json
{
  "item": {
    "id": "my-panel",
    "version": 1,
    "name": "My panel",
    "author": "Your name",
    "description": "The time and the load of the computer",
    "license": "CC0-1.0",
    "min_doca": "0.15.0"
  },
  "content": {
    "widget": {
      "options": [{ "id": "memory", "name": "Show memory", "on": true }],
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

Every widget has two forms, `compact` and `full`, and the person chooses. Each has a `size` and a `root`, the piece that holds the others.

| `size` | Width × height |
|---|---|
| `tiny` | 150 × 67 |
| `strip` | 316 × 67 |
| `small` | 150 × 150 |
| `medium` | 316 × 150 |
| `large` | 316 × 316 |

The widget can also stand upright. Doca swaps rows for columns by itself; if you don't like the result, describe that form in `upright`, next to `root`.

### Pieces

| `type` | Fields | What it does |
|---|---|---|
| `column`, `row` | `items`, `gap` | One piece after another, `gap` pixels apart |
| `stack` | `items` | One piece over another |
| `space` | | Takes what is left over |
| `text` | `value`, `size` (8 to 100), `bold`, `color` | A line of text, with data between braces: `"{time} · {day}"` |
| `icon` | `name`, `size`, `color` | `clock`, `calendar`, `music`, `battery`, `cpu`, `memory`, `note` |
| `bar`, `ring` | `value` | A level from empty to full: `battery`, `cpu`, `memory`, `music.position` |
| `chart` | `values` | The last minute of one to three levels |
| `month` | `monday` | The calendar of the month. `monday` starts the week on Monday |
| `cover` | | The cover of what is playing |
| `button` | `action` | `music.play`, `music.previous` or `music.next` |
| `devices` | | The battery of Bluetooth devices |
| `notes` | | A piece of paper to write on |
| `if` | `option`, `items`, `else` | Shows `items` with the option on and `else` with it off |

`color` is `text`, `dim` or `accent`. The colors come from the theme of whoever uses it. Up to 64 pieces, 8 levels deep.

### Data

| Between braces | Example |
|---|---|
| `time` | The time, 14:32 |
| `date` | The date, Thursday, December 31 |
| `day`, `weekday`, `month` | Day, weekday and month: 31, Thursday, December |
| `battery`, `charging` | The charge, and whether it is plugged in |
| `cpu`, `memory` | Processor and memory in use: 12%, 46% |
| `music.title`, `music.artist`, `music.position` | Title, artist and position of what is playing |

Windows, notifications, the clipboard and files are left out on purpose.

### Options

Up to four in `options`, each with an `id`, a `name` and `on`. They show up in the widget's menu. Use them with the `if` piece.

## Sending it

1. Put `item.json` and the pictures in a folder named after the `id`. The store repository's README shows how to get that folder from a `.doca`.
2. Open a pull request in the store's repository with the folder inside `items/`.
3. The automatic check says if something is missing. A person looks at the item before it goes in.

Only send what is yours or what its license lets you pass on. No logos of other companies in the icons.
