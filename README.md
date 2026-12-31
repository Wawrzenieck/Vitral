<div align="center">

<img src="packaging/icone/vitral-512.png" width="112" alt="Vitral icon">

# Vitral

**A new kind of glass for Windows.**<br>
A dock, a top bar and a dynamic island in one small native app for Windows 10 and 11.

**English** · [Português](README.pt-BR.md)

[**Download**](https://github.com/Wawrzenieck/Vitral/releases/latest) ·
[**Watch the video**](https://github.com/Wawrzenieck/Vitral/releases/download/v0.9.0/Vitral-video-en.mp4) ·
[**Full guide**](docs/GUIDE.md)

<img src="docs/imagens/en/capa.jpg" width="880" alt="Vitral, for Windows 10 and 11">

</div>

> [!NOTE]
> **Current version: 0.12.1.** Vitral is constantly updated, with new features and improvements.

## See it move

| The dock follows your mouse | Windows pour into their icon |
|---|---|
| ![Dock icons growing in a wave under the cursor](docs/imagens/en/anim-dock.webp) | ![A window flowing into its dock icon and back](docs/imagens/en/anim-genio.webp) |
| **Your music lives in the island** | **Snow on your dock** |
| ![Island open with cover, lyrics and controls](docs/imagens/en/anim-ilha.webp) | ![Snow settling on the dock](docs/imagens/en/anim-neve.webp) |

*Images from the presentation video. The interface is Vitral's own; the music, files and names are made up.*

## What it does

### Island

Sits at the top of the screen and grows when you need it.

- Cover, progress and controls for whatever is playing, with lyrics that follow the song.
- Volume, brightness, headphones, battery and Windows notifications.
- Timer and focus sessions, and dots that show when the camera or microphone is in use.
- AI agents: see when Claude Code, Codex or your own script is working, done or waiting for you.

<img src="docs/imagens/en/ilha.jpg" width="880" alt="Open island with the music player and lyrics">

### Dock

- Wave magnification, live window previews, app groups, folder stacks and three sets of pinned apps.
- Any edge of the screen, any monitor, or one dock on each monitor.
- Takes the place of the Windows taskbar. A tiny guard program brings the taskbar back if Vitral closes or crashes.

### Every window at once

`Ctrl+Alt+J` lays out every open window and virtual desktop. `Win+Alt` plus arrow keys arranges windows side by side.

<img src="docs/imagens/en/visao-janelas.jpg" width="880" alt="Overview with all open windows">

### Top bar

System tray icons, network, sound, battery, clock, calendar and weather, with a control center one click away.

| Controls | Calendar and weather |
|---|---|
| ![Control center with network, sound and battery](docs/imagens/en/controles.jpg) | ![Calendar and weather panels](docs/imagens/en/dia.jpg) |

### And the rest

- **Quick search:** apps, files, projects, clipboard history, calculations and commands.
- **Photo viewer:** zoom, rotate, crop, light and color, drawing and side by side comparison. It can be your default Windows viewer and uses no memory while closed.
- **File explorer:** native, with tabs, two sides, a preview and archives opened as folders (`Ctrl+Alt+E`).
- **Conversion wheel:** convert images, documents, audio and video, or shrink a photo to 200 KB (`Ctrl+Alt+C`).
- **Capture:** screen recording to MP4 or GIF, annotation, text recognition, ruler and eyedropper.
- **Desktop:** live and video wallpapers, widgets you drag anywhere and icon groups.
- **Phone:** exchange files and control the PC over your local network, with no phone app. Off by default.
- **Games:** Vitral disappears completely on the game's monitor; FPS, CPU and GPU strip, plus a quick browser that floats over the game.
- **Looks:** Living Glass and other themes, light, dark or following the sun, installable themes and icon packs.

<img src="docs/imagens/en/fotos.jpg" width="880" alt="Photo viewer with the light and color panel open">

| Light or dark | Conversion wheel |
|---|---|
| ![Light theme](docs/imagens/en/claro.jpg) | ![Conversion wheel with the shrink option selected](docs/imagens/en/roda.jpg) |

The interface comes in eight languages: English, Portuguese, Spanish, French, Italian, Russian, Japanese and Simplified
Chinese. Vitral starts in the language of your Windows.

## Install

1. Download `Instalar-Vitral.exe` from the [release page](https://github.com/Wawrzenieck/Vitral/releases/latest) and open it.
2. Windows may show "Windows protected your PC", because the program is not digitally signed yet. Choose **More info**, then **Run anyway**.

It installs for your user only and does not need administrator rights. To choose the folder, use **Advanced setup**. To remove it: Windows Settings › Apps › Vitral.

**Requirements:** Windows 10 version 2004 or later, or Windows 11, 64-bit (x64).

## Shortcuts

| Keys | Action |
|---|---|
| `Alt+Space` | Quick search (another free shortcut is used if this one is taken) |
| `Ctrl+Alt+J` | Every window at once |
| `Ctrl+Alt+E` | File explorer |
| `Ctrl+Alt+C` | Convert the selected files |
| `Ctrl+Alt+P` | Preview the selected file |
| `Ctrl+Alt+Space` | AI assistant (another free shortcut is used if this one is taken; see Settings › Shortcuts) |
| `Ctrl+Alt+A` | AI actions on the selected text |
| `Win+D` | Show the desktop on every monitor; press again to bring the windows back |
| `Alt+1` to `Alt+9` | Open or focus a dock app |
| `Ctrl+Alt+Shift+S` | Settings |
| `Ctrl+Alt+Shift+I` | Hide or show the island |
| `Ctrl+Alt+Shift+F12` | **Emergency:** bring the Windows taskbar back |

## Light by design

Vitral is written in Rust and draws straight on the graphics card. There is no web page behind the interface; only the quick
browser uses WebView2, and only while it is open. A module that is off uses no memory.

With the dock, bar and island on, recent idle measurements on the test laptop (Windows 10) averaged **12 to 25 MB of private
memory and under 0.5% CPU**. The project's limit is 40 MB. The newest features (window flow, one dock per monitor, snow and the
light glass) have not been measured yet. Every number, good or bad, is in [BENCHMARKS.md](BENCHMARKS.md) (in Portuguese).

## Privacy

- No ads and no usage tracking.
- Settings stay on your PC, in `%APPDATA%\Vitral`.
- The internet is used only by features that need it, such as lyrics (LRCLIB), album covers (MusicBrainz, off by default), weather (Open-Meteo), AI usage and the new version notice (one question to GitHub a day). Lyrics and the version notice are on by default and can be turned off.
- Nothing is injected into Windows Explorer.

## For developers

You need stable [Rust](https://rustup.rs) and Visual Studio Build Tools with C++ and the Windows SDK.

```powershell
cargo build --release
```

```powershell
cargo test --release
```

| Folder | What is inside |
|---|---|
| `apps/vitral` | The app: island, dock, bar, search, explorer and settings |
| `apps/vitral-guard` | The guard that restores the Windows taskbar |
| `apps/vitral-setup` | The installer |
| `apps/glass-lab` | Test bench for the glass effect |
| `crates` | Shared parts: rendering, glass, media, lyrics, conversion, system |
| `shaders` | Glass and wallpaper shaders (HLSL) |
| `packaging` | Icon, MSIX package and winget files |
| `docs` | Guides, plan and images |

**Documents:** [full guide](docs/GUIDE.md) · [guide in Portuguese](docs/GUIA.pt-BR.md) · in Portuguese only: [AI agent alerts](docs/AGENTES.md), [plan](docs/PLANO.md), [manual tests](docs/TESTES-MANUAIS.md)

## Videos

| | English | Portuguese |
|---|---|---|
| Landscape | [Watch](https://github.com/Wawrzenieck/Vitral/releases/download/v0.9.0/Vitral-video-en.mp4) | [Watch](https://github.com/Wawrzenieck/Vitral/releases/download/v0.9.0/Vitral-video-pt.mp4) |
| Vertical | [Watch](https://github.com/Wawrzenieck/Vitral/releases/download/v0.9.0/Vitral-video-vertical-en.mp4) | [Watch](https://github.com/Wawrzenieck/Vitral/releases/download/v0.9.0/Vitral-video-vertical-pt.mp4) |

## License

Copyright © 2026 Thiago Oliveira.

Vitral is free software under the [GNU General Public License, version 3](LICENSE). You can use it, study it, change it and share it. If
you distribute a version of your own, its source code must be available under the same license. Vitral comes with no warranty.

WebP photos are read by [image-webp](https://github.com/image-rs/image-webp), under the MIT or Apache 2.0 license.
