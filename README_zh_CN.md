<div align="center">

# ShareOneList

**把你的 Microsoft 365 文件管明白的桌面应用**

[![Release](https://img.shields.io/github/v/release/ituff/ShareOneList)](https://github.com/ituff/ShareOneList/releases)
[![Downloads](https://img.shields.io/github/downloads/ituff/ShareOneList/total)](https://github.com/ituff/ShareOneList/releases)
![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux%20%E2%80%A2%20x64%20%2B%20arm64-blue)

[English](./README.md) | 简体中文

[📥 下载安装](#-下载安装) · [✨ 功能总览](#-核心功能) · [💬 反馈问题](https://github.com/ituff/ShareOneList/issues)

</div>

---

ShareOneList 是一款专注 Microsoft 365 的跨平台桌面文件管理器。**国际版组织账户、国际版个人账户、世纪互联（21Vianet）账户**三种 Microsoft 365 在同一个应用里并行使用；浏览 OneDrive 与 SharePoint 就像操作本地资源管理器；内置 **AI 助手**让云盘"开口回答"——提问时自动检索你的文件，基于文件内容作答；**Teams 会议录像**聚合播放、一键下载。

桌面端和界面均由 Rust 编写。Tauri 2 管理窗口和系统集成，Yew 界面编译为 WebAssembly。应用沿用原有账号、配置、书签和聊天历史格式。

## ✨ 核心功能

### 🤖 AI 助手：直接问你的云盘

- 提问自动检索 OneDrive / SharePoint，读取 **docx / pptx / xlsx / pdf** 等文档内容后作答，回答附带**可点击的引用卡片**，来源可溯
- 文档解析持续跟进上游安全更新：特制或损坏的 Office / PDF 文件不会拖垮应用，AI 读取始终稳健
- 接入任意 OpenAI 兼容供应商：内置 OpenAI、Azure OpenAI、DeepSeek、阿里百炼、Moonshot、智谱、Ollama 预设，支持连接测试和在线拉取模型列表
- 推理模型的思考过程实时展示，结束后自动折叠为一行，随时展开回看
- 聊天历史本地保存：重启不丢会话，多轮上下文完整保留
- **AI 记忆**：用 `#remember` / `#forget` 沉淀你的偏好与习惯，后续对话自动生效，回答中会披露引用了哪些记忆

### 🎬 Teams 会议录像与 AI 纪要

- 聚合散落在 OneDrive、SharePoint 站点和 Microsoft Search 中的会议录像
- 内置播放器直接播放，一键下载；下载被策略限制的录像可用**流式提取**保存为 MP4（详见 [Wiki](https://github.com/ituff/ShareOneList/wiki)）
- **AI 会议纪要**：录像预览页一键调用默认 LLM，基于会议转录生成结构化纪要（概述 / 讨论要点 / 决定 / 行动项 / 未解决问题），弹窗内流式实时显示，可一键导出 Word 文档（.docx）
- **下载会议脚本**：Teams 转录一键导出为 .txt 纯文本，他人共享的录像同样支持

![](./ScreenShots/MeetingActions.png)

### 🧩 云盘挂载为本地磁盘

- 通过内置本地 WebDAV 网关，将 OneDrive 或 SharePoint 文档库挂载到 **Windows 资源管理器、macOS Finder 或支持 GVfs 的 Linux 文件管理器**
- 挂载可读写：直接在资源管理器 / Finder 里拖入上传（大文件自动分块续传）、重命名、移动、删除（删除进 OneDrive 回收站），Office 可原地保存
- 多账号、多挂载点：范围可选我的 OneDrive / 站点文档库 / 子目录，可自定义网关路径名与（Windows）盘符；挂载在下次启动时自动恢复
- Windows 诊断与一键修复（WebClient 服务、Basic 认证策略、50 MB 单文件上限）；macOS 走系统 NetFS 接口，失败给出明确错误

![](./ScreenShots/WebDavMount.png)

### ☁️ 三种 Microsoft 365，一个应用

- 国际版组织账户、国际版个人账户、世纪互联账户都是一等公民，各自提供合适的服务入口
- 多账户同时登录、并行浏览，可自定义别名和图标
- 世纪互联全流程适配：独立 OAuth 端点、Graph 端点、SharePoint 站点发现，与国际版会话完全隔离互不影响

### 🗺️ Drive Catalog 目录地图

- 跨站点、跨文档库的渐进式位置索引：随着浏览、搜索和使用 AI，它越来越知道你的文件在哪
- 让全局搜索和 AI 回答能直接命中 SharePoint 文档库深处的文件

### 🚀 为大文件而生的下载引擎

- 断点续传：下载中断、重启应用后都能接着下，失败批次从分块进度直接恢复
- 可校验的完整性：文件先落 `.tmp` 临时名（不被 OneDrive 同步客户端扫描），通过大小 + QuickXorHash 校验后才落正式名；**校验文件**按钮对已完成的批量任务逐文件比对云端，一键重新下载异常文件
- 逐文件真实错误信息，瞬时错误自动重试，右下角常驻进度胶囊随时回来看
- 批量下载：一次选中多个文件，归并为一个任务，进度与速度一目了然
- 国内加速：下载失败自动回退多个加速镜像，流式写入磁盘 + 实时进度

![](./ScreenShots/TaskVerify.png)

### 🔄 配置备份与恢复

- 一键导出 / 导入配置备份：包含全部设置与账户信息，换机、重装一步恢复
- 备份内容可勾选：登录凭据、AI 供应商配置与 Key、聊天记录与记忆、Drive Catalog、WebDAV 挂载、下载任务列表——含密钥的部分使用你设置的备份密码做 AES-256-GCM 加密
- 自动备份：选择一个账户及其 OneDrive 中的文件夹，设置或账户变更后自动上传最新备份；仅当勾选了聊天记录或目录地图且内容有变化时，启动/退出时才会额外备份

![](./ScreenShots/CloudBackup.png)

### 📌 托盘常驻与后台运行

- 可选**关闭窗口时驻留托盘**：关窗后云盘挂载与后台任务保持在线，从托盘图标重新打开或退出（退出前自动断开全部挂载）
- 退出保护：有挂载在使用时关应用会先询问——驻留托盘或断开全部挂载后退出；任务栏「关闭窗口」无法绕过提醒
- 可选开机自启动，均在 **设置 → 通用**

![](./ScreenShots/TrayGeneral.png)

### 还有这些

- 🔍 全局搜索：跨账户搜索，按来源账户、文件类型、修改日期筛选
- 👁 在线预览：图片、视频、Markdown、Office 文档，支持图片 / 视频缩略图
- 🗂 文件管理：书签、分享链接、重命名、删除、属性、转 PDF、存储容量显示
- 🖼 详细 / 缩略图 / 看图三种布局，拖拽上传，列头点击排序，长路径面包屑自动折叠
- 🔔 通知中心 + 应用内检查更新，正式版 / 测试版双更新通道
- 🌗 深色 / 浅色主题；English / 简体中文 / 日本語 / Deutsch 四种界面语言

## 📥 下载安装

从 [Releases](https://github.com/ituff/ShareOneList/releases) 下载对应平台的安装包：

| 平台 | 安装包 |
|---|---|
| Windows 10/11 x64 | `.exe` 安装包 / `.msi` / 绿色版 `.zip` |
| Windows 10/11 arm64 | `.exe` 安装包 / `.msi` / 绿色版 `.zip` |
| macOS Apple Silicon / Intel | `aarch64.dmg` / `x64.dmg` |
| Linux x64 | `amd64.deb` / `x86_64.rpm` |
| Linux arm64 | `arm64.deb` / `aarch64.rpm` |

Linux 桌面需要 WebKitGTK 4.1、D-Bus 用户会话和已解锁的 Secret Service 密钥环（例如 GNOME Keyring）。在 Debian 或 Ubuntu 上可用 `sudo apt install ./ShareOneList_版本_amd64.deb`，在 Fedora 上可用 `sudo dnf install ./ShareOneList-版本-1.x86_64.rpm`。请按实际版本与架构替换文件名。自动挂载需要 GVfs 的 WebDAV 后端（在 Debian 或 Ubuntu 上安装 `gvfs-backends`，如需本地路径再装 `gvfs-fuse`）。也可将设置中的连接信息复制到 WebDAV 客户端。使用挂载时请保持应用运行。

> 想第一时间尝鲜新功能？在 **设置 → 关于** 中把更新渠道切换为"测试版"，即可收到预发布版本推送。

<details>
<summary><b>macOS 首次打开提示"无法验证开发者"？</b></summary>

dmg 内已附带修复脚本 `fix-macos-gatekeeper.command` 和中英文说明——挂载 dmg 后双击脚本即可（若仍提示，右键 → 打开）。也可以手动执行：

```bash
xattr -cr /Applications/ShareOneList.app
open /Applications/ShareOneList.app
```

如果提示权限不足，请使用 `sudo xattr -cr /Applications/ShareOneList.app`。辅助脚本见 [scripts/fix-macos-gatekeeper.command](./scripts/fix-macos-gatekeeper.command)。

</details>

## 🚀 快速上手

1. 安装并启动 ShareOneList
2. 进入 **文件** 页，点击 **添加网盘**，登录你的 Microsoft 账户（可添加多个不同环境的账户）
3. 双击网盘开始浏览；也可以在首页直接 **搜索** 或 **问 AI**

## 📸 截图

| 首页 | 云盘 |
|---|---|
| ![](./ScreenShots/HomePage.png) | ![](./ScreenShots/CloudPage.png) |
| **网盘中心** | **文件浏览** |
| ![](./ScreenShots/DriveHubPage.png) | ![](./ScreenShots/DrivePage.png) |
| **网格布局** | **任务管理** |
| ![](./ScreenShots/GridLayout.png) | ![](./ScreenShots/TaskManager.png) |
| **书签** | **工具** |
| ![](./ScreenShots/BookmarksPage.png) | ![](./ScreenShots/ToolsPage.png) |
| **设置** | **深色模式** |
| ![](./ScreenShots/SettingsPage.png) | ![](./ScreenShots/DarkMode.png) |

## 🏢 企业管理员

在企业内批量部署 ShareOneList？Wiki 提供分云的**管理员部署指南**，覆盖租户级管理员同意（一条 URL 完成）、用户同意策略受限的处理、网络端点白名单：

- [国际版](https://github.com/ituff/ShareOneList/wiki/管理员部署指南-国际版) · [English](https://github.com/ituff/ShareOneList/wiki/Admin-Deployment-Guide-Global)
- [世纪互联版](https://github.com/ituff/ShareOneList/wiki/管理员部署指南-世纪互联版) · [English](https://github.com/ituff/ShareOneList/wiki/Admin-Deployment-Guide-21Vianet)

应用仅使用 Microsoft Graph 委托权限，严格以登录用户身份操作——不申请应用权限、无后台独立访问；令牌只保存在本机系统凭据库。

## ⚙️ 高级配置

应用内置国际版和世纪互联版的 Azure AD 客户端 ID，开箱即用。如需使用自己的 Azure AD 应用，请在 [portal.azure.com](https://portal.azure.com)（国际版）和 [portal.azure.cn](https://portal.azure.cn)（世纪互联版）分别注册，并在应用内配置。

## 🛠️ 从源码构建

需要稳定版 Rust、Node.js 22、npm 和 [Tauri 2 系统依赖](https://v2.tauri.app/start/prerequisites/)。Linux 的完整构建依赖见[构建工作流](.github/workflows/tauri-build.yml)。在 macOS 上使用 Xcode 命令行工具，在 Windows 上使用 MSVC 工具链和 WebView2。

```bash
git clone https://github.com/ituff/ShareOneList.git
cd ShareOneList/tauri-app
rustup target add wasm32-unknown-unknown
cargo install trunk --locked --version 0.22.3
cargo install wasm-bindgen-cli --locked --version 0.2.131
npm ci
npm run tauri dev
```

界面入口为 `src/main.rs`，命令桥接集中在 `src/ipc.rs`。原有播放器注入脚本仍处理跨域媒体。npm 用于运行 Tauri CLI、生成 Tailwind CSS 和执行浏览器测试。

运行 `cargo test --locked` 检查界面逻辑。运行 `npm run build` 后可用 `npm run test:ui` 在无头浏览器中验证模拟账号、导航和传输等流程。Windows 默认使用 Edge，其他平台使用 Chrome。后端测试使用 `cargo test --locked --lib --manifest-path src-tauri/Cargo.toml`。在 Windows 上请为该命令单独设置环境变量 `SHAREONELIST_TEST_LIBRARY=1`，让测试程序载入公共控件清单。使用 `npm run tauri build` 构建本机安装包。

### GitHub Actions 构建与发布

[构建工作流](.github/workflows/tauri-build.yml)支持手动运行，也会在推送及合并请求到 `main` 或 `tauri` 时执行。六个任务覆盖 Windows、macOS、Linux 的 x64 和 arm64，每个平台都可单独下载构建产物。

[发布工作流](.github/workflows/tauri-release.yml)在推送 `vX.Y.Z` 或 `vX.Y.Z-beta.N` 标签时调用同一构建矩阵。请先将 `package.json`、两个 `Cargo.toml` 和 `src-tauri/tauri.conf.json` 的基础版本统一为 `X.Y.Z`，更新锁文件，并在仓库根目录的 `CHANGELOG.md` 添加与完整标签匹配的二级标题和发布说明。发布前工作流会检查全部 12 个文件。当前未配置 Apple 开发者签名和公证。

欢迎通过 [Issues](https://github.com/ituff/ShareOneList/issues) 反馈问题或建议。
