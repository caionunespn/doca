<div align="center">

<img src="docs/media/icon.png" width="112" alt="Doca icon">

# Doca

**Your Windows, upgraded.**

A glass dock that takes the place of the Windows 11 taskbar, with a launchpad, a control panel<br>and an Alt+Tab you can search. No admin rights, no account, no telemetry.

[![Release](https://img.shields.io/github/v/release/caionunespn/doca?style=flat-square&color=4f7cff)](https://github.com/caionunespn/doca/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/caionunespn/doca/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/caionunespn/doca/actions/workflows/ci.yml)
[![Windows 11](https://img.shields.io/badge/Windows-11%20x64-0078d4?style=flat-square)](#install)
[![Rust](https://img.shields.io/badge/Rust-100%25-b7410e?style=flat-square)](#build-from-source)
[![MIT](https://img.shields.io/badge/license-MIT-3fb950?style=flat-square)](LICENSE)

**English** · [Português](README.pt-BR.md)

### [⬇&nbsp; Download for Windows 11](https://github.com/caionunespn/doca/releases/latest)

[Install](#install) · [Features](#features) · [Privacy](#privacy-and-security) · [Build](#build-from-source)

<br>

<a href="docs/media/doca.mp4"><img src="docs/media/demo.webp" width="100%" alt="The Windows taskbar turns into Doca, then its launchpad, control panel, themes and joined bars"></a>

<sub>▶ <a href="docs/media/doca.mp4">Watch the full video</a> (1 min, with sound). It is a faithful recreation of Doca; the apps, songs and windows in it are made up.</sub>

</div>

## Features

<table>
<tr>
<td width="50%" valign="top">
<img src="docs/media/dock.webp" width="100%" alt="A dock that follows your mouse">
<h3>A dock that follows your mouse</h3>
Icons grow in a wave under the pointer, show unread badges and progress, and take files you drop on them.
</td>
<td width="50%" valign="top">
<img src="docs/media/windows.webp" width="100%" alt="Peek into any window">
<h3>Peek into any window</h3>
Stop on a preview to see the window at its real size. Right-click it to snap, maximize or send it to another monitor.
</td>
</tr>
<tr>
<td width="50%" valign="top">
<img src="docs/media/launchpad.webp" width="100%" alt="Every app, one click away">
<h3>Every app, one click away</h3>
Press the Windows key. Search apps, files, settings and math, and drop one app on another to make a folder.
</td>
<td width="50%" valign="top">
<img src="docs/media/panel.webp" width="100%" alt="All your controls, one panel">
<h3>All your controls, one panel</h3>
Music, Wi-Fi, Bluetooth, brightness, microphone, notifications, tray icons and the volume of each app.
</td>
</tr>
<tr>
<td width="50%" valign="top">
<img src="docs/media/alt-tab.webp" width="100%" alt="Alt+Tab, now searchable">
<h3>Alt+Tab, now searchable</h3>
Live windows. Keep Alt down and type to filter by title or app.
</td>
<td width="50%" valign="top">
<img src="docs/media/appearance.webp" width="100%" alt="Make it yours">
<h3>Make it yours</h3>
Light or dark, clear or frosted glass, corners, size, zoom, and a color that can follow the album cover.
</td>
</tr>
<tr>
<td width="50%" valign="top">
<img src="docs/media/position.webp" width="100%" alt="Put it anywhere">
<h3>Put it anywhere</h3>
Drag the dock and the clock bar wherever you want, each lying down or standing up.
</td>
<td width="50%" valign="top">
<img src="docs/media/join.webp" width="100%" alt="Or snap both bars into one">
<h3>Or snap both bars into one</h3>
Drag the clock bar next to the icons and the two become one, on whichever side you like.
</td>
</tr>
</table>

### Themes and widgets

<a href="https://github.com/caionunespn/doca-loja"><img src="docs/media/store.webp" width="100%" alt="Six themes from the store, each with a widget dressed in it"></a>

Right-click an empty spot of Doca and choose **Store…**

- **Themes.** Colors, font, corners, icons and wallpaper all at once. **Try** dresses Doca right away; **Go back** returns everything as it was, your wallpaper included.
- **Widgets.** Clock, calendar, music, battery, PC usage, notes and more, each compact or full, on the desktop or above the windows. Put one against another, or against the dock, and they move together.
- **No repeats.** What a widget already shows can leave the bar. You choose.
- **Make your own.** Turn your look into a theme or write a widget, and send it to the store. [See how](docs/CREATE.md).

### More than a taskbar

- **Spaces.** Right-click the dock to save the windows you have open, where each one is and on which monitor. One click opens the apps again and puts everything back.
- **Screenshots at hand.** Take one and it waits by the dock for a few seconds: drag it into a chat, or copy the text in it.
- **Volume on the icon.** Roll the mouse wheel over an app to change only its sound.
- **Floating windows.** Right-click a preview to keep that window live in a corner of the screen while you do something else.
- **What is slowing you down.** Click the processor meter to see the heaviest apps, and calm one down or close it.
- **Who is listening.** The clock bar shows which app is using the microphone or camera. One click mutes the microphone.
- **Straight to the task.** Right-click an app for its own shortcuts, such as a new private window.
- **Drag the preview.** Pull a window out of its preview to any spot, edge or monitor.
- **Play from the preview.** The buttons an app puts under its thumbnail, such as play and pause, are there too.
- **Virtual desktops.** With more than one, the clock bar shows them. Click to pick, add or close one, or roll the mouse wheel to switch.
- **Right when you need it.** A card by the dock offers to open a finished download, open or eject a flash drive, and copy a sign-in code.
- **Small tools.** Pick a color from the screen, or turn a copied link into a QR code for your phone.

Doca speaks English, Spanish, French, German, Japanese, Simplified Chinese, Korean and Portuguese. It follows Windows, and you can pick another in the settings. It also works with screen readers, Windows contrast themes and touch.

And also: a keyboard language switcher, clipboard history kept only in memory, timer and pomodoro, recent files, app groups, Recycle Bin and Downloads on the dock, a backup of your settings, and bars that shrink or hide when you are not using them.

## Install

1. Download `Doca-Setup-<version>.exe` from [Releases](https://github.com/caionunespn/doca/releases/latest). You need 64-bit Windows 11 (x64).
2. Open it. There is nothing to configure, and your taskbar comes back if you quit or uninstall.

> [!IMPORTANT]
> Windows SmartScreen may show **"Windows protected your PC"**, because the installer has no paid code-signing certificate yet. Choose **More info**, then **Run anyway**. If you would rather not, you can [build it yourself](#build-from-source).

New versions show up as an arrow next to the clock and install only when you click **Update**.

## Shortcuts

| Keys | What it does |
|---|---|
| <kbd>Win</kbd> or <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Space</kbd> | Launchpad |
| <kbd>Alt</kbd>+<kbd>Tab</kbd> | Open windows, live |
| <kbd>Win</kbd>+<kbd>1</kbd> to <kbd>9</kbd> | The app in that place on the dock |
| <kbd>Win</kbd>+<kbd>Alt</kbd>+<kbd>V</kbd> | Clipboard history |

<details>
<summary><b>Tips and details</b></summary>
<br>

- **Move and resize:** drag the dots to the left of the first icon to move the dock; drag its ends or the separator to resize it. The clock bar has its own dots. You can hide them in **Settings → Position**.
- **Settings:** right-click the empty part of the dock, then **Settings…**. Every change applies at once.
- **Icons:** drag to reorder. Drag an open app among the pinned ones to pin it. Right-click for recent files.
- **Files:** drop them on an app to open, on a folder to move, or on the Recycle Bin.
- **App groups:** right-click a launchpad folder, then **Pin to Doca**. One icon opens everything in it.
- **Volume:** click the speaker and drag, click again to mute, or roll the mouse wheel over it.
- **Timer:** right-click the clock, or type `timer 15` in the launchpad.
- **Alt+Tab:** Delete closes the window, Esc gives up. You can hand it back to Windows in the settings.

</details>

<details>
<summary><b>The Windows taskbar did not come back</b></summary>
<br>

Uninstall Doca in **Settings > Apps**, or quit it from the right-click menu. If the taskbar is still missing, open Run (<kbd>Win</kbd>+<kbd>R</kbd>) or Task Manager (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Esc</kbd>) and run:

```bat
cmd /c "taskkill /f /im doca.exe & taskkill /f /im explorer.exe & start explorer.exe"
```

</details>

## Light on your PC

| Doca 0.12.0 | |
| --- | --- |
| Memory, idle | 44 MB |
| CPU, idle | about 0.25% of one core |
| Program size | 4 MB |
| Dock ready | 30 ms |
| Launchpad ready, with 120 apps | 46 ms |

Measured on an Intel Core i5-11400H with 16 GB and Windows 11, one monitor. The last two are the time Doca takes to prepare the window, not the time until it shows on the monitor. Run it on yours with [`benchmark.ps1`](docs/benchmark.ps1).

## Privacy and security

- **No telemetry, no account, no ads.** Doca only goes online to ask GitHub, when it opens and once a day, whether there is a new version. You can turn that off. The store only talks to GitHub when you open it. GitHub sees what any connection shows, such as your IP address.
- **Signed updates.** Doca refuses any update not signed with a key that is kept off GitHub.
- **A theme or widget is only data.** It has no code, doesn't go online and can't see your windows, files, notifications or clipboard. Doca only takes the ones in the signed catalog, or a `.doca` file you open yourself.
- **Clipboard history stays in memory.** It is gone in 8 hours or when Doca closes, and what password managers mark as secret is never kept. Text in screenshots is read by Windows, on your PC.
- **The sign-in code card is off by default.** When on, Doca reads notification text to find the code, in memory only, and copies it only when you click.
- **It does not see your Wi-Fi passwords:** new networks open the Windows dialog.
- **No admin rights** and no code injected into other programs.

On disk: the program in `%LOCALAPPDATA%\Programs\Doca`, and your preferences, pinned apps, spaces, icons, themes, widgets and notes in `%LOCALAPPDATA%\Doca`. Uninstalling removes both. A space keeps the apps and where their windows were, never window titles or open files.

Found a security problem? Please [report it privately](https://github.com/caionunespn/doca/security/advisories/new).

How releases are built and signed: [Builds and signatures](docs/CODE_SIGNING.md).

## Build from source

You need Rust, with either the Visual Studio C++ Build Tools or llvm-mingw, and Inno Setup 6.

```sh
cargo test --workspace
cargo build --release
ISCC installer\doca.iss
```

The installer goes to `target\installer`. Ideas and bugs are welcome in [Issues](https://github.com/caionunespn/doca/issues).

Want to help with the code? Start with [Contributing](CONTRIBUTING.md) and [How Doca works](docs/ARCHITECTURE.md). The code and its comments are in English.

## Credits

Created by **Caio Nunes** and released under the [MIT license](LICENSE).

- `compose`, `motion` and `shapes` come from [Smooth](https://github.com/fursonek/smooth) (MIT or Apache-2.0), and the tray technique from [ManagedShell](https://github.com/cairoshell/ManagedShell) (Apache-2.0). License texts are in [`installer/LICENSES.txt`](installer/LICENSES.txt).
- The font of the terminal themes is [VT323](https://github.com/phoikoi/VT323), by Peter Hull (OFL 1.1).
- Video: music ["Future Bass - Stellar Echo"](https://freemusicarchive.org/music/aurosonmusic/single/future-bass-stellar-echo/) by AurosonMusic ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)), edited; sounds by Kenney and Joseph Sardin (CC0). The Windows wallpaper and icons belong to Microsoft.

<sub>Doca is an independent project, not affiliated with Microsoft.</sub>
