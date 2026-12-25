<div align="center">
  <img src="assets/logo.png" alt="ZibraX logo" width="128" />

  # ZibraX

  **A native desktop reader for manga, manhwa, manhua, webtoons and comics.**

  Discover stories across 1,000+ online sources, build your library, and continue reading from the exact page where you stopped.

  <p>
    <a href="https://zeravrix.dev/">Official Website</a> ·
    <a href="https://zeravrix.dev/download/">Download</a> ·
    <a href="https://github.com/zeravrix/ZibraX/releases">Releases</a> ·
    <a href="https://github.com/zeravrix/ZibraX/issues">Report an Issue</a>
  </p>

  <p>
    <a href="https://github.com/zeravrix/ZibraX/releases">
      <img src="https://img.shields.io/github/v/release/zeravrix/ZibraX?label=Latest%20release" alt="Latest release" />
    </a>
    <img src="https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20macOS-2877C7" alt="Windows, Linux and macOS" />
    <img src="https://img.shields.io/badge/backend-Rust-dea584?logo=rust&logoColor=black" alt="Rust" />
    <img src="https://img.shields.io/badge/frontend-Tauri%20v2%20%2B%20Svelte%205-ff3e00?logo=svelte&logoColor=white" alt="Tauri v2 and Svelte 5" />
    <a href="LICENSE">
      <img src="https://img.shields.io/badge/license-GPL--3.0-blue.svg" alt="GPL-3.0 license" />
    </a>
  </p>
</div>

---

## About

**ZibraX** is the native Rust desktop edition of the **ZERAVRIX** reader family. It is designed for readers who want one place to discover titles, follow chapters, organize a library, and read online or offline.

The application combines a modular **Rust** engine with **Tauri 2** and **Svelte 5**. It runs on **Windows, Linux and macOS**, bundles its frontend into the desktop application, and does not require a Java installation.

## Screenshots

<table>
  <tr>
    <td width="50%" align="center">
      <strong>History</strong><br /><br />
      <img src="docs/assets/screenshot-history.webp" alt="ZibraX reading history and Continue Reading card" width="100%" />
    </td>
    <td width="50%" align="center">
      <strong>Favourites</strong><br /><br />
      <img src="docs/assets/screenshot-favourites.webp" alt="ZibraX favourites library grid" width="100%" />
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <strong>Explore and pinned sources</strong><br /><br />
      <img src="docs/assets/screenshot-explore.webp" alt="Explore page with pinned sources" width="100%" />
    </td>
    <td width="50%" align="center">
      <strong>Source catalog</strong><br /><br />
      <img src="docs/assets/screenshot-catalog.webp" alt="Searchable multi-language source catalog" width="100%" />
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <strong>Browsing a source</strong><br /><br />
      <img src="docs/assets/screenshot-source-browse.webp" alt="Browsing popular and latest titles from a source" width="100%" />
    </td>
    <td width="50%" align="center">
      <strong>Chapter updates feed</strong><br /><br />
      <img src="docs/assets/screenshot-feed.webp" alt="Latest chapter updates feed grouped by date" width="100%" />
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <strong>Reading experience</strong><br /><br />
      <img src="docs/assets/screenshot-reader.webp" alt="ZibraX full-screen manga and webtoon reader" width="100%" />
    </td>
    <td width="50%" align="center">
      <strong>Reader controls</strong><br /><br />
      <img src="docs/assets/screenshot-reader-settings.webp" alt="Reader modes, zoom, brightness, contrast and shortcuts" width="100%" />
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <strong>Downloads</strong><br /><br />
      <img src="docs/assets/screenshot-downloads.webp" alt="Chapter downloads queue with progress tracking" width="100%" />
    </td>
    <td width="50%" align="center">
      <strong>Appearance and themes</strong><br /><br />
      <img src="docs/assets/screenshot-settings-appearance.webp" alt="Accent palettes, display themes and motion settings" width="100%" />
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <strong>Performance and storage</strong><br /><br />
      <img src="docs/assets/screenshot-settings-storage.webp" alt="RAM cache, concurrency, disk cache budget and backup" width="100%" />
    </td>
    <td width="50%" align="center">
      <strong>Content and sources</strong><br /><br />
      <img src="docs/assets/screenshot-settings-sources.webp" alt="Content filter, Komga/Kavita servers and custom source domains" width="100%" />
    </td>
  </tr>
</table>

---

## Features

### Discover from 1,000+ online sources

- Browse a large, multi-language catalog of manga, manhwa, manhua, webtoons and comics.
- Search the catalog, filter sources by language, and pin the sources you use most.
- Includes integrations for sources such as MangaDex, MangaSwat, Azora, Team-X, Dilar, Asura Scans, Flame Comics and Toonily.
- Supports personal libraries through **Komga** and **Kavita**, as well as local **CBZ** archives.

### A reader that adapts to your style

- **Continuous mode** for long-form webtoons and vertical scrolling.
- **Single-page** and **two-page spread** modes for page-based reading.
- Resume from your saved page or reading position.
- Continue directly into the next chapter on desktop without manually returning to the title page.
- Adjust page fitting, reading direction, spacing, background and image display options.

### Read online or offline

- Download chapters for offline reading.
- Organize your titles and keep track of reading progress, history and favourites.
- Store downloaded chapters as portable **`.cbz`** archives.
- Uses SQLite-backed local storage for application data and reading progress.

### Z Browser for protected sources

Some websites require browser-based verification before their content can be accessed. ZibraX includes **Z Browser**, an in-app webview where you can complete supported verification challenges. Its session cookies can then be synchronized with the native reader's network client.

### A customizable desktop experience

- Svelte 5 interface with multiple themes, dark mode and AMOLED-friendly options.
- Customizable accent colors and reader preferences.
- Updates feed for chapters from your saved library.
- Configurable content filtering, including an NSFW filter.

---

## The ZERAVRIX family

ZibraX is part of the wider **ZERAVRIX** project, with separate editions for desktop and Android.

| Edition | Platform | Technology | Project |
| --- | --- | --- | --- |
| **ZibraX** — native desktop edition | Windows, Linux, macOS | Rust, Tauri 2, Svelte 5 | [This repository](https://github.com/zeravrix/ZibraX) |
| **ZERAVRIX Phone** — mobile edition | Android | Native Android | [ZERAVRIX-Phone](https://github.com/zeravrix/ZERAVRIX-Phone) |
| **ZERAVRIX-PC** — classic desktop edition | Windows, Linux | Kotlin / JVM; Java 21 runtime | [ZERAVRIX-PC](https://github.com/zeravrix/ZERAVRIX-PC) |

Visit the [official ZERAVRIX website](https://zeravrix.dev/) for downloads and information about all editions.

---

## Download and installation

Get the latest version from the **[official ZERAVRIX download page](https://zeravrix.dev/download/)** or the **[ZibraX GitHub Releases](https://github.com/zeravrix/ZibraX/releases)** page.

- **Windows (x64):** Download `ZibraX-v1.0.6-PC-Setup.exe` (full setup wizard with shortcuts, uninstaller, and automatic WebView2 bootstrapper) or `ZibraX-v1.0.6-PC-Portable.exe` / `.zip` (no installation needed).
- **Linux (x86_64):** Download `ZibraX-v1.0.6-Linux-x86_64.tar.gz` or `.zip`, extract it, and launch `zibra-desktop`.
- **macOS (Apple Silicon & Intel):** Download `ZibraX-v1.0.6-macOS-arm64.dmg` (M1/M2/M3/M4) or `ZibraX-v1.0.6-macOS-x64.dmg` (Intel), open it, and drag **ZibraX** into **Applications**.

ZibraX is the Rust desktop edition and does not need Java. For the Android or classic JVM editions, use the corresponding downloads on the official website.

---

## Build from source

### Requirements

- [Rust stable toolchain](https://rustup.rs/)
- [Node.js 20.19+ or 22.12+](https://nodejs.org/) and npm
- The platform-specific dependencies required by [Tauri 2](https://v2.tauri.app/start/prerequisites/)

### Build

```bash
# Clone the repository
git clone https://github.com/zeravrix/ZibraX.git
cd ZibraX

# Install frontend dependencies
npm install

# Build the Svelte frontend
npm run build

# Compile the native desktop application
cargo build --release -p zibra-desktop
```

The release executable is produced in `target/release/` (`zibra-desktop` on Linux).

To start the Tauri development environment after installing dependencies:

```bash
npm run tauri dev
```

> **Note:** Linux builds require the system libraries for Tauri's WebKitGTK webview. Follow the official [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your distribution before building.

---

## Repository structure

```text
ZibraX/
├── assets/                 # Logo and branding assets
├── docs/assets/            # README screenshots
├── crates/
│   ├── zibra-core/         # Application data, library, storage and downloads
│   ├── zibra-sources/      # Source catalog, registry and source engines
│   └── zibra-reader/       # Page loading, image processing and reader cache
├── src/                    # Svelte frontend
├── src-tauri/              # Tauri desktop host and native commands
├── distribution/           # Distribution and packaging files
├── Cargo.toml              # Rust workspace configuration
└── package.json            # Frontend and Tauri CLI dependencies
```

---

## Support and feedback

Found a bug or have an idea for an improvement? Please open an issue in the [ZibraX issue tracker](https://github.com/zeravrix/ZibraX/issues). Include your operating system, ZibraX version, and steps to reproduce the problem when possible.

For downloads and information about the other editions, visit [zeravrix.dev](https://zeravrix.dev/).

## License

ZibraX is distributed under the **GNU General Public License v3.0 (GPL-3.0)**. See the [`LICENSE`](LICENSE) file for the full license text.
