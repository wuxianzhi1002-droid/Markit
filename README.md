# Markit

一个使用 Rust、**GPUI 0.3.0** 和 pulldown-cmark 的跨平台轻量原生 Markdown 阅读与编辑器（无 Electron / WebView2 依赖，无内置中文字体包）。

[下载最新版本](https://github.com/wuxianzhi1002-droid/Markit/releases/latest)

## 安装与使用

- **Windows**：下载 `Markit-0.9.0-win-x64-setup.exe` 安装（可选桌面快捷方式及 `.md` 文件关联），或解压 `Markit-0.9.0-win-x64-portable.zip` 直接运行 `Markit.exe`（可在「外观与设置 → 文件关联」免管理员注册）。
- **macOS（Apple Silicon + Intel 通用版）**：下载 `Markit-0.9.0-macos-universal.dmg`，将 `Markit.app` 拖入「应用程序」文件夹。首次打开如提示未签名，请在「系统设置 → 隐私与安全性」中选择「仍要打开」或右键「打开」。
- **Linux（`x86_64`，Wayland + X11）**：
  - Debian/Ubuntu 安装包：`sudo apt install ./Markit-0.9.0-linux-x86_64.deb`（包含桌面图标、MIME XML 与 `.md` 文件关联）。
  - 便携版：解压 `Markit-0.9.0-linux-x86_64.tar.gz` 后直接运行 `./Markit`，或执行 `./install.sh` 安装到 `~/.local`。基于 Ubuntu 22.04（glibc 2.35+）构建，运行时需要 Vulkan 或 EGL 驱动。

## 功能亮点

- **纯图标 34 px 顶栏（110% 图标）+ 原生悬浮提示**：顶栏与菜单按钮统一为 Lucide 风格线性纯图标（放大至 110%，目录使用 `panel-left`），悬停高亮并显示名称与快捷键。居中显示最近三级路径并**优先保留完整文件名**，点击复制完整路径（两侧空白区拖动窗口 / 双击最大化）。
- **多标签页 + 独立窗口**：单文件时自动隐藏标签栏保持极简顶栏，打开第 2 个文档起显示 28 px 标签条（未保存圆点、中键关闭、`+`、`Ctrl+Tab` / `Ctrl+Shift+Tab`、`Ctrl+W`）。打开文件自动去重/复用空白标签/新开标签；`Ctrl+T` / `⌘T` 新建标签页，`Ctrl+N` / `⌘N` 新建独立编辑窗口。
- **统一视图模式下拉 & 悬停式「最近打开 ›」**：阅读模式 / 源码编辑 / 同步预览收进同一个图标下拉菜单；同步预览模式下右侧提供独立 `⇄` 按钮一键互换左右分屏位置并持久化。「最近打开 ›」悬停展开双行文件名优先列表，并支持一键清空或禁用/启用记录。
- **纯 Rust Mermaid 图表渲染**：内置 `mermaid-rs-renderer`（无浏览器 / Node.js），支持流程图、时序图、类图等常用图形，带 `图表 / 源码` 切换、黑罩看图器缩放平移、右键复制图片或源码、错误优雅回退源码以及 PDF 矢量 SVG 内联导出。
- **真行内混排与自适应线框表格**：内置 `InlineFlowElement` 支持文字与行内 LaTeX 公式同行自然折行，表格内 `#dadce0` 浅灰线框、无表头/斑马纹底色，列内容完整折行不截断。
- **跨公式选区复制与无按钮黑罩看图器**：支持跨段落、表格与 `$…$` / `$$…$$` 公式拖选复制；右键公式可单独复制 LaTeX 源码。单击本地图片或 Mermaid 图表打开半透明黑罩看图器，滚轮缩放、拖拽平移、双击切换 100% / 适应窗口，点击黑罩或按 `Esc` 关闭。
- **480 px 窄版外观与设置弹窗、本机字体选择与实时预览**：4 套预设（默认浅色 / 柔和浅色 / 暖纸阅读 / 深色夜间）采用迷你窗口可视化色块卡片并支持顶部「恢复默认」；下方左右对齐「字体」（中文 / 西文 / 代码本机字体搜索选择器，支持 GPUI `FontFallbacks` 混排回退与 PDF 导出字体栈同步）与「字号」（正文字号 / 行高 / 段距，代码字号与正文字号统一），内置全宽「阅读 / 源码」实时预览卡片；PDF 导出支持注入 `custom.css`，详见 [docs/CUSTOM_CSS.md](docs/CUSTOM_CSS.md)。
- **分平台文件关联**：Windows（免管理员 HKCU `RegisteredApplications` + 设置页跳转）、macOS（现代 UTI `Info.plist` 声明）与 Linux（`shared-mime-info` XML + `xdg-mime`）。
- **右侧进度滑动条 & 分层自适应换行目录**：阅读与编辑区右侧均提供可拖动进度滑块；目录在阅读/编辑/分屏全模式可用，H1–H6 按字号、字重与颜色逐级区分，调宽时自动折行。
- **系统原生字体渲染**：直接走 Windows DirectWrite / macOS CoreText / Linux Fontconfig，无内置中文字体包。

## 常用快捷键

| 快捷键（Windows / Linux） | 快捷键（macOS） | 功能 |
| --- | --- | --- |
| `Ctrl+T` | `⌘T` | 新建标签页 |
| `Ctrl+W` | `⌘W` | 关闭当前标签页 |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | `Ctrl+Tab` / `Ctrl+Shift+Tab` | 切换下一个 / 上一个标签页 |
| `Ctrl+N` | `⌘N` | 新建独立窗口 |
| `Ctrl+O` | `⌘O` | 打开文件（当前窗口新开/切换标签） |
| `Ctrl+S` / `Ctrl+Shift+S` | `⌘S` / `⇧⌘S` | 保存 / 另存为 |
| `Ctrl+Shift+P` | `⇧⌘P` | 导出为 PDF |
| `Ctrl+E` | `⌘E` | 切换阅读 / 源码编辑 |
| `Ctrl+Shift+E` | `⇧⌘E` | 切换同步预览 |
| `Ctrl+B` | `⌘B` | 显示 / 隐藏目录 |
| `Ctrl+F` | `⌘F` | 查找 |
| `Ctrl+滚轮` / `Ctrl+0` | `⌘+滚轮` / `⌘0` | 缩放页面 / 重置为 100% |

## 本地构建

```powershell
cargo test --locked
cargo build --release --locked
```

详见 [ARCHITECTURE.md](ARCHITECTURE.md)。
