<div align="center">

# ShareOneList

**The desktop app that gets your Microsoft 365 files under control**

[![Release](https://img.shields.io/github/v/release/ituff/ShareOneList)](https://github.com/ituff/ShareOneList/releases)
[![Downloads](https://img.shields.io/github/downloads/ituff/ShareOneList/total)](https://github.com/ituff/ShareOneList/releases)
![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux%20%E2%80%A2%20x64%20%2B%20arm64-blue)

English | [简体中文](./README_zh_CN.md)

[📥 Download](#-download) · [✨ Features](#-features) · [💬 Issues](https://github.com/ituff/ShareOneList/issues)

</div>

---

ShareOneList is a cross-platform desktop file manager built for Microsoft 365. **Global organization accounts, Global personal accounts, and China (21Vianet) accounts** all live side by side in one app; browse OneDrive and SharePoint like a native file explorer; the built-in **AI assistant** answers questions about *your* files — it searches your cloud first, then answers based on what it finds; and **Teams meeting recordings** are aggregated for instant playback and one-click download.

Rust powers the desktop backend and the Yew interface compiled to WebAssembly. Tauri 2 handles windows and native integration. Existing accounts, configuration, bookmarks and chat history retain their original formats.

## ✨ Features

### 🤖 AI assistant: ask your cloud directly

- Questions automatically search OneDrive / SharePoint, read **docx / pptx / xlsx / pdf** content, and answer with **clickable citation cards** — every claim traceable to a file
- Document parsing tracks upstream security updates: crafted or corrupted Office / PDF files can't take the app down, so AI reading stays robust
- Works with any OpenAI-compatible provider: built-in presets for OpenAI, Azure OpenAI, DeepSeek, Alibaba Bailian, Moonshot, Zhipu, and Ollama, with connection testing and online model listing
- Reasoning models show their thinking live, then collapse into a single line you can expand anytime
- Chat history is stored locally: conversations survive restarts with full multi-turn context
- **AI memory**: capture your preferences with `#remember` / `#forget`; they apply to future chats and are disclosed inside answers

### 🎬 Teams meeting recordings & AI minutes

- Aggregates recordings scattered across OneDrive, SharePoint sites, and Microsoft Search
- Play in the built-in player, download in one click; recordings locked by download policy can still be saved as MP4 with the **streaming extractor** (see the [wiki](https://github.com/ituff/ShareOneList/wiki))
- **AI meeting minutes**: one click on the recording preview generates a structured summary (overview / discussion points / decisions / action items / open questions) from the meeting transcript with your default LLM — streamed live and exportable as a Word (.docx) document
- **Transcript export**: save the Teams transcript as a .txt file — works for recordings shared by others, too

![](./ScreenShots/MeetingActions.png)

### 🧩 Cloud drives as real disks

- Mount OneDrive / SharePoint document libraries in **Windows Explorer, macOS Finder or a GVfs-enabled Linux file manager** through the local WebDAV gateway
- Read-write mounts: drag files onto the drive to upload (resumable for big files), rename, move, and delete right from Explorer / Finder — deletes land in the OneDrive recycle bin, Office saves in place
- Multiple accounts and mount points: scope each mount to My OneDrive, a site document library, or a subfolder; custom gateway path names and (on Windows) drive letters; mounts restore automatically on the next launch
- Windows diagnostics with one-click repair (WebClient service, Basic auth policy, 50 MB per-file limit); macOS mounts go through the system NetFS interface with clear error messages

![](./ScreenShots/WebDavMount.png)

### ☁️ Three flavors of Microsoft 365, one app

- Global organizations, Global personal (Microsoft account), and China (21Vianet) accounts are all first-class citizens, each with the service entries that fit it
- Sign in to multiple accounts across cloud environments and browse in parallel, with custom aliases and icons
- Full 21Vianet adaptation — dedicated OAuth endpoints, Graph endpoints, and SharePoint site discovery — with sessions fully isolated from the Global cloud

### 🗺️ Drive Catalog

- A progressive location index across sites and document libraries: the more you browse, search, and ask, the better it knows where your files live
- Lets global search and AI answers hit files buried deep in SharePoint document libraries

### 🚀 A download engine built for big files

- Resumable downloads: pick up after interruptions and app restarts — even failed batches resume from their chunk progress
- Verifiable integrity: files land as `.tmp` first (invisible to the OneDrive sync client), pass a size + QuickXorHash check, and only then take their final name; the **Verify files** button re-checks any finished batch against the cloud, and one click re-downloads anything that doesn't match
- Real per-file error messages, retryable/transient errors handled automatically, and a background-friendly progress pill
- Batch downloads: select many files, get one task with clear progress and speed
- Mirror acceleration: automatic fallback across download mirrors, streamed to disk with live progress

![](./ScreenShots/TaskVerify.png)

### 🔄 Config backup & restore

- One-click export / import of a backup with all settings and accounts — migration and reinstall in one step
- Backup contents are selectable: sign-in credentials, AI provider config & keys, chat history & memories, Drive Catalog, WebDAV mounts, download task list — secret-bearing sections are AES-256-GCM encrypted with your own backup password
- Auto backup: pick an account and a folder in its OneDrive — every settings or account change uploads the latest backup automatically, and startup/exit backups kick in only when chat history or the catalog map is selected and has changed

![](./ScreenShots/CloudBackup.png)

### 📌 Tray resident & background friendly

- Optional **close-to-tray**: closing the window keeps mounts and background tasks alive; reopen or quit from the tray icon (quit unmounts drives cleanly)
- Exit protection: with drives mounted, closing the app asks first — stay in tray or unmount everything and quit; taskbar "Close window" can't bypass it
- Optional launch-at-startup, both in **Settings → General**

![](./ScreenShots/TrayGeneral.png)

### And more

- 🔍 Global search across accounts, filterable by account, file type, and modified date
- 👁 Online preview for images, videos, Markdown, and Office documents, with thumbnails
- 🗂 Bookmarks, share links, rename, delete, properties, convert to PDF, storage usage
- 🖼 Details / grid / gallery layouts, drag-and-drop upload, sortable columns, collapsing breadcrumbs
- 🔔 Notification center and in-app update checks with stable / beta update channels
- 🌗 Dark / light theme; English, 简体中文, 日本語, and Deutsch UI

## 📥 Download

Grab the installer for your platform from [Releases](https://github.com/ituff/ShareOneList/releases):

| Platform | Installer |
|---|---|
| Windows 10/11 x64 | `.exe` setup / `.msi` / portable `.zip` |
| Windows 10/11 arm64 | `.exe` setup / `.msi` / portable `.zip` |
| macOS Apple Silicon / Intel | `aarch64.dmg` / `x64.dmg` |
| Linux x64 | `amd64.deb` / `x86_64.rpm` |
| Linux arm64 | `arm64.deb` / `aarch64.rpm` |

Linux requires WebKitGTK 4.1, a desktop D-Bus session and an unlocked Secret Service keyring such as GNOME Keyring. Install the downloaded file with `sudo apt install ./ShareOneList_VERSION_amd64.deb` on Debian or Ubuntu, or `sudo dnf install ./ShareOneList-VERSION-1.x86_64.rpm` on Fedora. Substitute the actual version and architecture. Automatic mounting uses the GVfs WebDAV backend (`gvfs-backends` on Debian and Ubuntu, plus `gvfs-fuse` for local paths). You can also copy connection details from Settings to a WebDAV client. Keep ShareOneList running while using mounts.

> Want new features as soon as they ship? Switch the update channel to **Beta** in **Settings → About** to receive pre-release versions.

<details>
<summary><b>macOS says the app "can't be verified"?</b></summary>

The dmg bundles a fix script (`fix-macos-gatekeeper.command`) with bilingual instructions — mount the dmg and double-click the script (if macOS still complains, right-click → Open). Or run manually:

```bash
xattr -cr /Applications/ShareOneList.app
open /Applications/ShareOneList.app
```

If the command reports insufficient permissions, use `sudo xattr -cr /Applications/ShareOneList.app`. The helper script is at [scripts/fix-macos-gatekeeper.command](./scripts/fix-macos-gatekeeper.command).

</details>

## 🚀 Getting started

1. Install and launch ShareOneList
2. Open **Files**, click **Add drive**, and sign in with your Microsoft account (add as many accounts as you like, across cloud environments)
3. Double-click a drive to browse — or use **Search** / **Ask AI** straight from the home page

## 📸 Screenshots

| Home | Cloud |
|---|---|
| ![](./ScreenShots/HomePage.png) | ![](./ScreenShots/CloudPage.png) |
| **Drive Hub** | **File browsing** |
| ![](./ScreenShots/DriveHubPage.png) | ![](./ScreenShots/DrivePage.png) |
| **Grid layout** | **Task manager** |
| ![](./ScreenShots/GridLayout.png) | ![](./ScreenShots/TaskManager.png) |
| **Bookmarks** | **Tools** |
| ![](./ScreenShots/BookmarksPage.png) | ![](./ScreenShots/ToolsPage.png) |
| **Settings** | **Dark mode** |
| ![](./ScreenShots/SettingsPage.png) | ![](./ScreenShots/DarkMode.png) |

## 🏢 For IT administrators

Rolling ShareOneList out across your organization? The wiki has per-cloud **admin deployment guides** covering tenant-wide admin consent (one URL), handling restricted user-consent policies, and the network endpoint whitelist:

- [Global cloud](https://github.com/ituff/ShareOneList/wiki/Admin-Deployment-Guide-Global) · [中文版](https://github.com/ituff/ShareOneList/wiki/管理员部署指南-国际版)
- [Microsoft 365 operated by 21Vianet](https://github.com/ituff/ShareOneList/wiki/Admin-Deployment-Guide-21Vianet) · [中文版](https://github.com/ituff/ShareOneList/wiki/管理员部署指南-世纪互联版)

The app only uses delegated Microsoft Graph permissions and acts strictly as the signed-in user — no application permissions, no background access. Tokens stay in the local OS credential store.

## ⚙️ Advanced configuration

The app ships with default Azure AD client IDs for both Global and 21Vianet — no setup needed. To use your own Azure AD applications, register them at [portal.azure.com](https://portal.azure.com) (Global) and [portal.azure.cn](https://portal.azure.cn) (21Vianet) separately and configure the client IDs in the app.

## 🛠️ Build from source

Install stable Rust, Node.js 22, npm and the [Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/). The [build workflow](.github/workflows/tauri-build.yml) lists the Linux build dependencies. Use Xcode Command Line Tools on macOS and MSVC with WebView2 on Windows.

```bash
git clone https://github.com/ituff/ShareOneList.git
cd ShareOneList/tauri-app
rustup target add wasm32-unknown-unknown
cargo install trunk --locked --version 0.22.3
cargo install wasm-bindgen-cli --locked --version 0.2.131
npm ci
npm run tauri dev
```

The UI entry point is `src/main.rs`. The Tauri bridge lives in `src/ipc.rs`. The existing player injection script handles cross-origin media. npm runs the Tauri CLI, Tailwind CSS and browser tests.

Run `cargo test --locked` to test the interface logic. After `npm run build`, use `npm run test:ui` to exercise navigation, transfers and simulated accounts in headless Edge on Windows or Chrome on other platforms. Test the backend with `cargo test --locked --lib --manifest-path src-tauri/Cargo.toml`. On Windows set `SHAREONELIST_TEST_LIBRARY=1` for this command only so the test harness loads its Common Controls manifest. Build a local installer with `npm run tauri build`.

### GitHub Actions builds and releases

The [build workflow](.github/workflows/tauri-build.yml) runs manually and on pushes or pull requests to `main` and `tauri`. Six jobs produce downloadable artifacts for Windows, macOS and Linux on x64 and arm64.

The [release workflow](.github/workflows/tauri-release.yml) reuses that matrix for tags such as `vX.Y.Z` and `vX.Y.Z-beta.N`. Set the same base version `X.Y.Z` in `package.json`, both Cargo manifests and `src-tauri/tauri.conf.json`. Refresh the lockfiles and add a level-two heading matching the full tag with release notes in the root `CHANGELOG.md`. The workflow checks all 12 assets before publishing. Apple Developer ID signing and notarization are not configured.

Questions or feedback? Open an [issue](https://github.com/ituff/ShareOneList/issues).
