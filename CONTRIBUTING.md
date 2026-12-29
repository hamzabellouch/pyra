# Contributing

Before reading, you may know what [Tauri](https://tauri.app/) is and what it does. In short, it's a lightweight cross-platform desktop framework powered by **Rust** and the operating system's native webview, allowing Pyra to stay tiny, fast, and responsive across Windows, Linux, and macOS.

For bug reports and feature requests, please search in issues first (including the closed ones). If there're no duplicates, feel free to [submit an issue](https://github.com/hamzabellouch/pyra/issues/new) with an issue template.

**We'll probably ignore and close your issue if it's not using the existing templates or doesn't contain sufficient description.**

For questions or any other ideas to improve, you can join our official e-mail : hamzabellouchcontact@gmail.com or [Social Media platforms](https://sites.google.com/view/hamzabellouch/).


## Disclaimer

This is a personal project built to craft a lightweight Dynamic Island-style desktop capsule with Rust and Tauri. Please keep expectations reasonable while development continues toward stability.


## Bug Report

When submitting a bug report, please make sure your issue contains **enough** information for reproducing the problem, including your operating system and version, Pyra version, build type (`portable` or `installer`), active settings (theme, monitor, opacity, language), and other fields in the issue template.



## Feature Request

Pyra is and will remain a clean, lightweight, fast top capsule for desktop operating systems, focusing on minimal resource usage and native OS integration. Thus, **we'll avoid adding heavy background services or features that bloat memory and CPU usage.**

The app centers around five lightweight tabs and capsule states:

- **Media (`Now Playing`):** Live playback controls, album art, seeking, and real-time audio visualization (WASAPI Loopback on Windows, CSS fallback where native metering is not yet implemented).
- **Shortcuts, File Shelf, Timer & Tools:** Quick links to websites/apps/folders, drag-and-drop file shelf with thumbnails, custom countdown timer, screenshot, screen color picker, and built-in OCR.

Because Pyra prioritizes speed and simplicity, not all feature requests will be accepted and implemented in the app. [Why not add an option for that?](https://neugierig.org/software/blog/2018/07/options.html)



## Pull Request

If you wish to contribute to the project by submitting code directly, please first leave a comment under the relevant issue or file a new issue, describe the changes you are about to make.

To avoid multiple pull requests resolving the same issue, let others know you are working on it by saying so in a comment, or ask the issue to be assigned to yourself.



## New contributors

Scan through our [existing issues](https://github.com/hamzabellouch/pyra/issues) to find one that interests you. Issues labeled `good first issue` are a good place to start exploring tasks that are up-for-grab for newcomers. (Do not hesitate to ask for more details or clarifying questions on the issue!)



## Building From Source

Fork this project, make sure you have **Rust (stable)** and **Node.js 22+** (for Tauri CLI) installed, and compile the release build:

- **Portable executable (Windows):** run `cargo build --release --features tauri/custom-protocol` inside `src-tauri/`.
- **Installers & bundles (Windows / Linux / macOS):** run `npx @tauri-apps/cli@2 build` from the repository root (Linux also requires WebKitGTK 4.1 development libraries; see `.github/workflows/build.yml` for the exact dependencies).
