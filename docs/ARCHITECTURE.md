# How Doca works

[Português](ARCHITECTURE.pt-BR.md)

Doca is one program made of small crates. Explorer keeps running: Doca hides its taskbar and puts its own windows in the same place.

```mermaid
flowchart LR
    subgraph watchers [Other threads]
        W["windows, status, controls, notices, search, update"]
    end
    subgraph ui [Interface thread]
        Q[("Event queue")] --> D["doca: State"]
        D --> V["dock, launchpad, panel, clipboard, widgets"]
    end
    W -- Event --> Q
    V -- "…Action" --> Q
    V --> C["compose, motion, shapes"]
    G["guard process"] -. "gives the taskbar back" .-> T["Windows taskbar"]
```

## The loop

`crates/doca/src/main.rs` runs one message loop. Everything that happens becomes an `Event` in a single queue: a window opened, the volume changed, someone clicked an icon. The loop handles them one at a time, updates `State` and tells the windows what to show.

The visible parts do not know each other. The dock, for example, receives a list of items and reports what the person did as a `DockAction`. The types they exchange live in `types`, which has no Windows code.

## The crates

| Crate | What it does |
| --- | --- |
| `doca` | Joins the parts: event loop, state, settings file, start-up |
| `types` | Types the parts exchange, with no Windows code |
| `dock` | The dock, the clock island, the settings and store windows and the window switcher |
| `widgets` | The widgets on the screen: layout, drawing and the ones that come with Doca |
| `store` | The format of store items: reads, checks and keeps them; never online |
| `launchpad` | Full-screen app grid with folders and search |
| `panel` | Glass panel: controls, background apps and notifications |
| `clipboard` | Clipboard history and the last screenshot, in memory only |
| `apps` | Installed programs: list, icons, opening, recent files, each app's own tasks |
| `windows` | Open windows: list, actions, change notices and putting them back in place |
| `taskbar` | Hides the Windows taskbar and always gives it back |
| `tray` | Tray icons of other programs |
| `hotkeys` | The keyboard hook, for the Windows key and Alt+Tab |
| `controls` | Per-app volume, brightness, music, Wi-Fi and Bluetooth |
| `status` | Clock, network, battery, volume, keyboard language, and microphone and camera in use |
| `notices` | Windows notifications |
| `search` | Calculator, settings and file search, all local |
| `access` | What a screen reader hears in each window, and the finger on the screen |
| `i18n` | The interface texts in each language; `t("…")` finds one by its Portuguese text |
| `update` | Finds, checks and downloads new versions and store items; the only one online |
| `compose`, `motion`, `shapes` | Drawing, springs and colours, from [Smooth](https://github.com/fursonek/smooth) under MIT or Apache-2.0 |

## Drawing

Each piece of glass is a layer in the Windows compositor (`Windows.UI.Composition`), which moves and blurs it without our help. Direct2D paints inside a layer only when its content changes. That is why the dock can animate while using little processor time.

Windows only sees a hand-painted window, so each one describes its parts to the `access` crate in a function called `heard`. What a screen reader asks for comes back as a click in the middle of that part. Under a contrast theme, `contrast` reads the Windows colors and the whole palette uses them.

With transparency effects turned off in Windows, live blur is not available, so each window uses a blurred copy of the wallpaper (`wallpaper.rs`).

## Giving the taskbar back

This is the most important promise in the code:

1. Before hiding the taskbar, `taskbar` writes its current state to disk.
2. A second process, started with `--guarda`, waits for the main one to end, for whatever reason, and restores the taskbar.
3. If even that fails, the next start sees the note on disk and restores it first.

This is why the Task Manager shows two `doca.exe`.

## Clipboard

Only `clipboard` reads the clipboard. It respects the marks password managers use to exclude secrets, keeps everything in memory, overwrites the bytes when it drops them, and hides its window from screen recordings.

## Updates

Each release has an `atualizacao.txt` with the version, size and SHA-256 of the installer, signed with a key that never goes to GitHub. `update` checks the signature, refuses older versions, and keeps the downloaded file locked between checking and running it.

## Store

An item is a `.doca` file: a line with the size, a JSON header and the pictures. `store` refuses unknown fields, pictures nobody uses, anything over the limits and whatever isn't PNG or JPEG, before decoding. No piece runs code, opens an address or reads anything beyond the list of data in `types/src/item.rs`. How to write one: [CREATE.md](CREATE.md).

The catalog is a JSON signed with a key of its own, not the one for releases, and carries the size and SHA-256 of each file. `update` downloads it when the store opens, and `doca` never accepts a number lower than the last one seen. With the store closed there is no window, thread or connection.

Each block (dock, clock bar and widgets) has its own place in `types/src/block.rs`: loose on a monitor or attached to the side of another block. All the math is there, with no Windows code.

Before changing the wallpaper, Doca writes the old one to disk. If it crashes during a trial, the next start gives it back.

## Where things are saved

| What | Where |
| --- | --- |
| Program | `%LOCALAPPDATA%\Programs\Doca` |
| Settings, pinned apps and folders | `%LOCALAPPDATA%\Doca\config.json` |
| Icon cache | `%LOCALAPPDATA%\Doca\icones` |
| Store items, and the last catalog | `%LOCALAPPDATA%\Doca\loja` |
| Notes of the widgets | `%LOCALAPPDATA%\Doca\notas.json` |
