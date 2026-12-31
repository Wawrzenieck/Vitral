# Vitral: full guide

**English** · [Português](GUIA.pt-BR.md) · [Back to the start](../README.md)

What each part does, its shortcuts and its options. The measurements, plan and project rules are in Portuguese:
[BENCHMARKS.md](../BENCHMARKS.md), [PLANO.md](PLANO.md) and [CLAUDE.md](../CLAUDE.md).

**On this page:** [Install](#install) · [Island](#dynamic-island) · [Dock](#dock) · [Top bar](#top-bar) · [Settings](#settings) ·
[Games and browser](#games-and-quick-browser) · [More features](#more-features) · [Package](#package) · [Build](#build) ·
[Glass test bench](#glass-test-bench) · [Measure](#measure)

## Install

Download the installer from the [releases page](https://github.com/Wawrzenieck/Vitral/releases) and open it. It installs for your
user only, without administrator rights, in `%LOCALAPPDATA%\Programs\Vitral`, with a Start menu shortcut and the option to start
with Windows. To keep it in another folder, choose **Advanced setup**; if Vitral is already installed, it moves there. To uninstall: Windows Settings › Apps › Vitral › Uninstall.

To build the installer yourself:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\montar-instalador.ps1
```

The result is `dist\Instalar Vitral.exe`. Options: `--desinstalar` (uninstall), `--silencioso` (silent), `--destino <folder>`,
`--foto <folder>` (draws its screens to PNG) and `--idioma <code>` (language).

## Dynamic island

Sits at the top of the main monitor, on Living Glass.

- **Music** from any player that talks to Windows (Spotify, YouTube in the browser, Media Player and others): cover, title, progress
  and controls. Short pauses do not close the island, and the glass takes a touch of the cover's colour.
  - Click the **progress bar** to jump to that point.
  - Click the **cover or title** to bring the player to the front.
  - **Mouse wheel** over the island changes the volume, 2% per step.
  - **Bars that dance to the sound** are off by default, because they use about 0.5% CPU while music plays.
- **Synced lyrics** (LRCLIB): the current line shows in the island; open, it also shows the next one. They are on by default and use
  the internet; turn them off in the right-click menu. Lyrics are cached in `%APPDATA%\Vitral\cache\letras`.
- **Online covers** (off by default): some players send no album cover, or only their own icon. Turn this on in Settings, on the dynamic
  island page, and Vitral looks the cover up on MusicBrainz and the Cover Art Archive (free, no account). Only in those cases it sends
  the song and artist names. Covers are cached in `%APPDATA%\Vitral\cache\capas`.
- **Alerts** for volume, brightness (laptop screen), audio output and headphones (with battery level, if Bluetooth reports it),
  charger, and low battery at 20% and 10%.
- **Click a lyric line** to jump the song to it.
- **Join meetings:** when a calendar event with a video call (Meet, Teams, Zoom, Webex and others) is about to start, the island offers
  **Join**. The same button is in the calendar. Turn it off in Settings, Apps page.
- **Allow or deny Claude Code from the island**, off by default (Settings, Artificial intelligence page). Commands too long to show whole
  can only be answered in the terminal. For file changes the island shows the path and the number of lines, not the content.
- **Timer:** open the island with no music playing and choose 5, 15, 25 or 45 minutes.
- **Camera and microphone in use:** small icons while any app is using them. When an app opens the microphone, the island shows its name
  and icon (Settings, Island page, to turn this off).
- **Notifications** show the app's own icon, who sent the message and the text.
- **AI agents** (Claude Code and others): see who is working and for how long. Setup is in [AGENTES.md](AGENTES.md), in Portuguese.
- **Starts with Windows** by default. To change it: right-click the island. Disabling Vitral in Task Manager's Startup tab is respected.
- **Shrink while music plays** (Settings → Dynamic island, or right-click the island): after 3, 5, 10 or 30 seconds it becomes a thin line and stops
  covering browser tabs. It comes back when the song changes or the mouse rests at the top. Off by default.
- Hides by itself in full screen and games.

Rest the mouse on the island, or click it, to open it. Right-click for glass quality, shape (attached notch or floating island), size,
monitor, lyrics, the dock and top bar switches, appearing in screenshots, hiding and quitting.

Shortcuts: `Ctrl+Alt+Shift+I` hides or shows it, `Ctrl+Alt+Shift+Q` quits Vitral.
Choices are saved in `%APPDATA%\Vitral\config.ini`, with a copy in `config.ini.bak`.

## Dock

A glass app bar, part of the same program and on by default.

- Starts with the apps **pinned to the Windows taskbar**; after a thin line come the open apps that are not pinned.
- **Wave magnification** as the mouse passes. A dot below means the app is open: wider for the app in use, orange when it wants attention.
- **Click** opens the app, or brings it forward; click again to minimize. With several windows, each click goes to the next one.
  Middle click opens a new window.
- **Live thumbnails:** rest the mouse on an open app to see its windows. Click one to go to it; the **×** or a middle click closes it.
- **Drag** a pinned app to move it. Drag it up and release to remove it. Hold one icon over another to group the two.
- **Notification count** on each icon: how many notifications the app has sent since you last opened it (Settings, Dock, to turn off).
- **Music in the preview:** a player's window thumbnail has previous, play/pause and next buttons.
- **Right-click an app:** window list, new window, pin or unpin, close.
- **Right-click the dock:** when to hide (never, when a window touches it, always), icon size, magnification, the Windows taskbar, and turning the dock off.
- In borderless full screen, the dock can become a mini dock at the top.
- Turned the dock off and want it back? Right-click the **island** → "Dock". Without the dock, the Windows taskbar is never hidden.

### Hiding the Windows taskbar

With the dock on, the Windows taskbar is hidden and the dock takes the bottom of the screen. To bring it back, right-click the dock
and turn that option off. No Windows files are changed and nothing is injected into Explorer:

- The **guard** (`vitral-guard.exe`, about 1 MB) restores the taskbar if Vitral closes, freezes or fails.
- **Emergency shortcut: `Ctrl+Alt+Shift+F12`** restores it at once, even if Vitral is frozen.
- When you quit Vitral or shut down, the taskbar goes back to how it was, including its auto-hide setting.
- If Explorer restarts, nothing is duplicated.
- **Safe mode:** if Vitral fails twice in a row while opening, it starts without hiding the taskbar and with simple glass.

## Top bar

Icons in glass groups at the sides of the monitor, with the island in the middle. On narrow screens, **More** holds what did not fit.
Maximized windows stop below the bar. If you prefer, it can float **over windows** or **hide by itself** until the mouse touches the top of
the screen: choose it in the welcome steps, in Settings, or by right-clicking the bar, **Screen space**.

- **Your items, your order:** drag an icon along the bar to move it. Right-click any of them to hide it, or open **Bar items** to choose what
  appears. The same switches are in Settings, on the top bar page.

- **Left:** the **house** goes to the desktop and back; the **gear** opens Vitral's settings (click again to close);
  the **Recycle Bin** opens on one click and minimizes on the next; the **wrench** opens the Windows Control Panel and is hidden by default
  (right-click the bar, **Bar items**, to show it);
  the **magnifier** opens Vitral's Start menu (right-click: system menu); the **power button** has shut down, restart, sleep, lock and
  sign out; then the app in use, virtual desktops when there is more than one, and an information group with AI usage, focus, weather and, optionally,
  CPU and memory.
- **Right:** **system tray** icons (click, right-click and tooltips work as usual), network, sound, battery, date and time.
- **Control center** (the two little switches) puts network, sound, brightness and microphone in one panel. A click turns things on or off;
  **holding** (or clicking the name below) opens the list of networks or devices, or the sound panel, right there.
- **Show in screenshots:** by default Vitral stays out of screenshots and recordings, so the glass never captures itself. The option (welcome
  steps, Settings, or the P key on the island) covers the bar, the dock, the island and the panels; while it is on, the glass is static.
- **Network** opens connections: Wi-Fi, Bluetooth, projecting, airplane mode, hotspot and VPN. **Wi-Fi networks** lists the networks nearby,
  and you connect right there, password included. **Bluetooth devices** lists the paired ones, and headphones and speakers have a connect
  button. Company networks and pairing something new still open in Windows. On recent versions of Windows 11, the network list needs
  Location to be on; the panel says so and takes you there.
- **Sound** opens volume, mute, microphone volume and mute, output device and volume per app. The mouse wheel over it changes the volume.
- **Battery** opens battery, brightness (laptop screen, or external monitors with DDC/CI) and power.
- **Clock** opens the month calendar.
- **Local servers** (localhost), for people who code: off by default, in the bar's right-click menu.

### How tray icons get here

Programs send their icons to the first "Shell_TrayWnd" window they find. Vitral creates an invisible window with that name, keeps a
copy of each icon and **passes everything on to Explorer**, which keeps working as before. If Vitral closes, programs go back to
talking only to Explorer, which already has every icon. Vitral's code for this was written from scratch.

## Settings

Open with `Ctrl+Alt+Shift+S`, or right-click the island or the top bar. There are pages for appearance, island, dock, top bar, shortcuts,
Vibe Coding (AI agents and usage), phone, desktop, glass and general options. The **Explore** page has buttons that demonstrate each
feature right away.

**New versions:** once a day Vitral asks GitHub whether there is a newer version. If there is, the island says so once, the gear on the bar
gets a blue dot, and the bar's right-click menu shows **Download version…**. It sends nothing about you and installs nothing by itself.
It is on by default; turn it off in Settings, "Tell me when a new version is out".

## Games and quick browser

- **Vitral gets out of the way in games:** on the game's monitor the island, the bar and the dock disappear completely, and nothing of ours
  shows up or moves over it. Alt+Tab goes back to Windows' own. Most games are recognized automatically; if one is not, add it in
  Settings, Apps page, **My games**.
- `Ctrl+Alt+Shift+F` toggles the FPS, CPU and GPU strip. It sits at the top right of the monitor with the borderless full screen
  window, and clicks pass through it.
- `Ctrl+Alt+Shift+B` opens or closes the quick browser. `Ctrl+L` goes back to the address box and `Esc` closes it. WebView2 loads when
  the window opens and ends when it closes.
- If Windows restricts the FPS counter, the strip says so and still shows CPU and GPU when available. Games in exclusive full screen
  can cover both windows; use the game's borderless window mode.

## More features

- **Photo viewer:** type "photos" in the search, use **View and edit in Vitral** in the explorer's right-click menu, or make it the
  Windows default in Settings, Tools page, **Open photos with Vitral** (Windows asks you to choose it yourself on the screen that opens).
  - **View:** zoom at the mouse pointer, arrows, thumbnails, full screen (`F11`), slideshow (`F5`), photo details (`I`) and comparing two
    photos. `F1` shows every shortcut.
  - **Edit** (`E`): crop, straighten, rotate, mirror, light and color, ready styles, drawing, text, pixelate and resize, all with undo.
  - **Save:** a copy next to the photo by default. **Save to photo** sends the original to the Recycle Bin. Rotating a JPG loses no quality.
  - **Opens on its own:** JPG, PNG, BMP, TIFF, ICO, animated GIF, WebP, SVG, PSD (the final image, without layers), TGA and QOI. **RAW, HEIC,
    AVIF and JPEG XL** need Microsoft extensions; if one is missing, the viewer says which.
  - **Limits:** text inside an SVG is not shown; editing an animated GIF or WebP saves a still frame only; EXR and HDR do not open.
- **File explorer** (`Ctrl+Alt+E`): two sides in one window (`Ctrl+D`; `Tab` changes side), a preview beside the list (`Alt+P`), Downloads
  grouped by date, and ZIP, 7z, RAR and TAR opened as folders (`Ctrl+E` extracts). You can copy out of an archive but not drag out of it
  yet; password-protected archives do not open.
- **Widgets anywhere:** Settings, Widgets page, **Arrange the widgets**. Drag each one, with snapping, and pick its size and style.
- **Click a screen corner to show the desktop**, off by default (Settings, Desktop page). Another click brings that monitor's windows back.
- **Dock on any edge** and a **bar style** that fills the whole edge: right-click the dock → position on screen.
- **Drag to the dock:** drop shortcuts, programs, folders or files to pin them. Dropped on an app, files open with it; dropped on a
  pinned folder, they are copied there, with Windows' own undo.
- **App groups**, **folder stacks**, **three dock profiles** and **browser profiles** (Chrome, Edge, Brave, Vivaldi, Firefox).
- **Custom icons** and **icon packs** in `%APPDATA%\Vitral\pacotes-de-icones`.
- **One dock per monitor:** each dock's right-click menu changes only that monitor.
- **Magnify in place:** the icon grows without pushing its neighbours.
- **Windows flow into the dock** when minimized from it, and back out. Click midway to reverse. A window's own minimize button keeps
  the Windows animation.
- **Every window at once** with `Ctrl+Alt+J`.
- **Island in five positions**, and **alerts above the dock** when the island is hidden.
- **Installable themes:** `.ini` files in `%APPDATA%\Vitral\temas` for colour, opacity, corners, refraction, shine, grain, saturation and accent.
- **Glass engine:** "with refraction" (default) or "light", where Windows blurs the background and Vitral does not read the screen.
- **Snow or rain on the dock**, off by default. It can follow your city's weather.
- **Shrink an image to a size** (200 KB, 500 KB, 1 MB or 2 MB) from the conversion wheel. Converting Office documents needs Word or LibreOffice.
- **Notifications only in the island**, on by default: Windows' pop-ups leave the screen and everything stays in the notification center.

## Package

- Icon: `packaging\icone\gerar_icone.py` creates the `.ico` and package images.
- MSIX: `powershell -ExecutionPolicy Bypass -File packaging\msix\montar.ps1` creates `target\msix\Vitral.msix`.
- winget: files in `packaging\winget\manifesto`. Vitral is not on the Microsoft Store or winget yet.

## Build

You need stable Rust (`rustup`) and Visual Studio Build Tools with C++ and the Windows SDK.

```powershell
cargo build --release
```

```powershell
.\target\release\vitral.exe
```

Demonstrations with made-up data, for screenshots: `vitral.exe --prints --demo musica-aberta`. Other names include `dock-lupa`,
`barra-calendario`, `barra-controles`, `configuracoes` and `agentes`.

## Glass test bench

```powershell
.\target\release\glass-lab.exe --hud
```

Opens a test dock near the bottom of the main monitor.

| Shortcut (Ctrl+Alt+Shift + …) | What it does |
|---|---|
| 1 / 2 / 3 / 4 | Low / Medium / High / Economy quality |
| B | Switch capture method (Desktop Duplication ↔ Graphics.Capture) |
| H | Measurements panel |
| P | Appear in screenshots (static glass) |
| L | Change the lights |
| M | Next monitor |
| Q | Quit |

Logs are in `%APPDATA%\Vitral\logs\`.

## Measure

```powershell
powershell -ExecutionPolicy Bypass -File scripts\medir.ps1 -Processo vitral -Minutos 10
```

Results go to `medicoes\`. How to compare with similar apps: [COMPARAR.md](COMPARAR.md), in Portuguese.
