# Markit

一个使用 Rust、**GPUI 0.3.0** 和 pulldown-cmark 的跨平台轻量原生 Markdown 阅读与编辑器（无 Electron / WebView2 依赖，无内置中文字体包）。

[下载最新版本](https://github.com/wuxianzhi1002-droid/Markit/releases/latest)

## 安装与使用

- **Windows**：下载 `Markit-0.8.1-win-x64-setup.exe` 安装（可选桌面快捷方式及 `.md` 文件关联），或解压 `Markit-0.8.1-win-x64-portable.zip` 直接运行 `Markit.exe`。
- **macOS（Apple Silicon + Intel 通用版）**：下载 `Markit-0.8.1-macos-universal.dmg`，将 `Markit.app` 拖入「应用程序」文件夹。首次打开如提示未签名，请在「系统设置 → 隐私与安全性」中选择「仍要打开」或右键「打开」。

## 功能亮点

- **阅读优先 + 极简 34 px 顶栏**：左侧图标、「文件」菜单（新建 / 新开窗口、打开、另存为、导出为 PDF、最近打开）和目录开关；居中显示最近三级路径，**点击即可复制完整文件路径**（两侧空白区拖动窗口 / 双击最大化）；右侧为正文宽度、缩放比例、「编辑 / 阅读」、「同步预览」、「外观」以及统一自绘矢量 SVG 窗口控制按钮。
- **合并「新建 / 新开窗口」与原生多窗口**：按 `Ctrl+N` / `⌘N` 创建 `未命名.md` 进入编辑（当前窗口为空白时直接复用，已有内容时自动新开窗口），`Ctrl+S` 保存时若无路径则弹出原生保存对话框。每次打开 `.md` 文件（打开、最近记录、拖拽或 Finder）默认独立新开窗口。
- **左预览、右编辑同步分屏**：按 `Ctrl+Shift+E` / `⇧⌘E` 开启左右分屏双向同步滚动，左侧实时预览，右侧自适应软换行源码编辑器（含行号与语法底色）。
- **真行内混排与自适应线框表格**：内置 `InlineFlowElement` 支持文字与行内 LaTeX 公式同行自然折行，表格内 `#dadce0` 浅灰线框、无表头/斑马纹底色，列内容完整折行不截断。
- **跨公式选区复制与无按钮黑罩看图器**：支持跨段落、表格与 `$…$` / `$$…$$` 公式拖选复制；右键公式可单独复制 LaTeX 源码。单击本地图片打开半透明黑罩看图器，滚轮缩放、拖拽平移、双击切换 100% / 适应窗口，点击黑罩或按 `Esc` 关闭。
- **结构化主题与 PDF 附加 CSS**：内置默认浅色 / 柔和浅色 / 暖纸阅读 / 深色夜间 4 套预设及字号、行高、段距调节；`custom.css` 仅原样透传给无头浏览器 PDF 导出。
- **右侧进度滑动条 & 自适应换行目录**：阅读与编辑区右侧均提供可拖动进度滑块；目录在阅读/编辑/分屏全模式可用，调宽时自动折行。
- **系统原生字体渲染**：直接走 Windows DirectWrite / macOS CoreText，无内置中文字体包，Windows 安装包仅约 7 MiB。

## 本地构建

```powershell
cargo test --locked
cargo build --release --locked
```

详见 [ARCHITECTURE.md](ARCHITECTURE.md)。
