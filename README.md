# Pyra
<h3 align="center">One Capsule. Zero Clutter. Pure Speed.</h3>
<p align="center">
An open-source, lightweight Dynamic Island-style desktop capsule built with Rust and Tauri v2 for Windows, Linux, and macOS.
</p>

> [!NOTE]
> The project is largely stable with core features in place, while active development continues for stability improvements.
>
> ![Project Progress](https://img.shields.io/badge/Progress-50%25-brightgreen?style=for-the-badge)

<img width="2688" height="1512" alt="PYRA" src="https://github.com/user-attachments/assets/dd994872-b3f3-4d93-980c-b826409758ab" />

> [!IMPORTANT]
> Pyra will be always free for everyone, and open source!

## Overview

**Pyra** is a lightweight, fast, and clean morphing top capsule for desktop operating systems (**Windows**, **Linux**, and **macOS**).  
Sitting quietly at the top-center edge of your screen, it stays tucked away in **`Peek`** mode (showing only the top third), smoothly drops into a live **`Capsule`** for media or countdown timers, and expands into a sleek horizontal bar with five practical tabs.

Pyra is built using **Rust**, **Tauri v2**, and **native OS APIs** to deliver silky-smooth `Liquid` animations with minimal CPU and memory footprint.

The application focuses on simplicity, privacy, and responsiveness — operating **100% locally** with zero telemetry, zero ads, and zero background bloat.

## Screenshots

*(Add screenshots to an `Images/` directory and embed them here when ready.)*

<br>

## ⭐ Features — Cross-Platform Desktop Capsule

| Feature | Description | Platform Support | Resource Impact |
| :--- | :--- | :--- | :--- |
| **Media (`Now Playing`)** | Live playback controls, cover art, seek bar, and **real-time 4-band audio equalizer** reacting accurately to loud/quiet audio & mute | Windows (`SMTC` + `WASAPI Loopback`), Linux (`MPRIS`), macOS (`AppleScript`) | **0% capture when idle/hidden** |
| **Shortcuts** | Starts completely empty — add websites, apps/files (with `.lnk` arguments), or folders via native picker or drag-and-drop | Windows, Linux, macOS | Instant local launch |
| **File Shelf (`Shelf`)** | Temporary drag-and-drop shelf with real thumbnails and quick clipboard copy / native drag-out | Windows, Linux, macOS | References only (no file copying) |
| **Timer** | Countdown timer with a custom label, live circular progress ring inside the capsule, and gentle completion tone | Windows, Linux, macOS | Minimal |
| **Tools** | Quick **Screenshot**, **Screen Color Picker** (`#HEX` copied to clipboard), and built-in **OCR** text extraction | Native OS tools (Windows OCR, platform fallbacks) | On-demand only |
| **Appearance & Controls** | Dark/Light theme, Windows taskbar color matching, hover glow, opacity & size sliders, multi-monitor picker, fullscreen auto-hide, **Arabic (RTL) / English / French** | Windows, Linux, macOS | Lightweight WebView |

### Keyboard Shortcuts

* **`Alt + Space`** : Expand / collapse the capsule.
* **`Ctrl + Alt + M`** : Hide / show Pyra completely.
* **`Esc`** : Step back or cancel color picking.

### <a name="TechStack"></a> 🛠 Tech Stack & Architecture

Pyra follows a clean modular Rust + Tauri v2 architecture with isolated platform layers (`windows/`, `linux/`, `macos/`) for maximum maintainability and performance.

* `Rust (Edition 2021)` & `Tauri v2` (Lightweight native desktop runtime)
* `Vanilla HTML / CSS / JavaScript` UI (`ui/`) — zero frontend framework bundle overhead
* `Isolated Platform Abstraction` (`src-tauri/src/platform/{windows,linux,macos}`)
* `Windows Native APIs`: `SMTC` (Media Controls), `WASAPI Loopback` (4-band real-time audio meter), `DWM` / `GDI` (Taskbar color & Color Picker), `Windows.Media.Ocr` (Built-in OCR), `IShellItemImageFactory` (Real thumbnails), `WebView2` low-memory / suspend lifecycle
* `Linux Integration`: `WebKitGTK 4.1`, `MPRIS` media controls, native fallbacks
* `macOS Integration`: `WebKit`, private API transparency, media & tools integration
* `Global Shortcuts` (`tauri-plugin-global-shortcut`) & `System Tray` icon
* `Local Storage` (`%APPDATA%\com.pyra.app` on Windows with automatic one-time legacy migration; `~/Library/Application Support/com.pyra.app` on macOS; `$XDG_CONFIG_HOME/pyra` or `~/.config/pyra` on Linux)
* `GitHub Actions CI/CD` (`.github/workflows/build.yml`) building Windows, Linux & macOS releases with `SHA256SUMS.txt`

## 🔥 Installation

1. Go to the Releases page:
   https://github.com/hamzabellouch/pyra/releases

2. Download the file that matches your operating system and preferred mode:

| Platform | Portable (No Install) | Setup (Installer) |
| :--- | :--- | :--- |
| **Windows** | `Pyra-v<version>-Windows-Portable.exe` | `Pyra-v<version>-Windows-Setup.exe` (`NSIS`) |
| **Linux** | `Pyra-v<version>-Linux-Portable.AppImage` (`~77 MB`, self-contained)<br>`Pyra-v<version>-Linux-x86_64.tar.gz` (lightweight archive, requires system `webkit2gtk-4.1`) | `Pyra-v<version>-Linux-Setup.deb` (`Debian`/`Ubuntu`/`Kali`) |
| **macOS** | `Pyra-v<version>-macOS-Portable.dmg` | `Pyra-v<version>-macOS-Setup.pkg` |

3. Launch the portable build directly (or run the installer for your platform). On Windows, user settings (`config.json`), shelf items (`shelf.json`), and cached icons (`cache/`) are stored cleanly in `%APPDATA%\com.pyra.app`.

4. Optionally verify your download against the attached `SHA256SUMS.txt`.

### Optional Media Helpers (Browser / YouTube Now Playing)

- **Windows:** Works out of the box (`SMTC` + `WASAPI Loopback`).
- **macOS:** Spotify & Apple Music work out of the box. To also show **YouTube & browser media** (especially on **macOS 15.4+ Sequoia / Tahoe**), install [`media-control`](https://github.com/ungive/media-control) (or `nowplaying-cli` as fallback):
  ```bash
  brew install media-control
  ```
- **Linux:** `.deb` recommends `playerctl`, `xclip`/`wl-clipboard`, `tesseract-ocr`, `maim`, `gpick`, `zenity`, and `ffmpegthumbnailer`. If you use `.AppImage` or `.tar.gz`, install `playerctl` for browser/MPRIS media controls (and `.tar.gz` also requires `webkit2gtk-4.1` / `gtk3`, e.g., `sudo pacman -S webkit2gtk-4.1 gtk3` on Arch or `sudo dnf install webkit2gtk4.1 gtk3` on Fedora):
  ```bash
  sudo apt install playerctl xclip tesseract-ocr tesseract-ocr-ara
  ```

## 🔨 Building from Source

> To build Pyra locally, make sure you have **Rust (stable)** and **Node.js 22+** installed.
> 1. Clone the repository: `git clone https://github.com/hamzabellouch/pyra.git`
> 2. **Windows portable `.exe`:** run `cargo build --release --features tauri/custom-protocol` inside `src-tauri/`.
> 3. **Installers & cross-platform bundles:** run `npx --yes @tauri-apps/cli@2 build --bundles nsis` (Windows), `--bundles appimage,deb` (Linux, with WebKitGTK 4.1 dev packages), or `--bundles app,dmg` (macOS; the `.pkg` setup installer is packaged from the built `.app` via `pkgbuild` in CI).
> 4. Automated builds and tag publishing are handled via `.github/workflows/build.yml`.

> [!WARNING]
> There is always a possibility of error, so we assume no responsibility for any inaccuracies.

### <a name="Copyright©2027"></a> Copyright © 2027

Thank you for checking out Pyra. If you have any feedback or suggestions, feel free to contact us:
hamzabellouchcontact@gmail.com

Stay connected and follow us on:  
[WhatsApp](https://whatsapp.com/channel/0029Vb7MArw0LKZMpjjqOk2P) | [Facebook](https://facebook.com/hamzabellouch0) | [Instagram](https://instagram.com/hamzabellouch0) | [Twitter](https://twitter.com/hamzabellouch0) | [Telegram](https://t.me/hammzabellouch) | [LinkedIn](https://www.linkedin.com/in/hamzabellouch)
