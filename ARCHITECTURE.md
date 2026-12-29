# Markit 软件架构文档（v0.8.1 · GPUI 0.3.0）

> 独立仓库：`https://github.com/wuxianzhi1002-droid/Markit`（默认分支：`main`）
>
> 本版基于 GPUI 0.3.0 原生 GPU 渲染架构迭代，完整移除 Arke 集成，重做行内公式混排、自适应表格、双侧滚动条、左预览右软换行编辑分屏、统一自绘 SVG 窗口控制与多窗口打开流程。

---

## 1. 项目概述与核心指标

**Markit** 是一款以**阅读优先**为目标的跨平台原生 Markdown 桌面阅读与编辑器，基于纯 Rust + **GPUI 0.3.0** 构建（Windows D3D11 + DirectWrite，macOS Metal + CoreText），**不捆绑 Electron、Chromium、WebView2 或内置中文字体包**。

| 指标 | v0.7.0（egui） | v0.8.0（GPUI） | v0.8.1（Markit 独立仓库） |
| --- | --- | --- | --- |
| GUI 渲染框架 | `eframe 0.38.1` + `egui` | `gpui 0.3.0` + 平台原生后端 | `gpui 0.3.0` + 平台原生后端 |
| 内置中文字体 | **11.8 MiB**（`ReaderHan-*.ttf.z`） | **0 B（已删除）** | **0 B**（DirectWrite / CoreText 原生中文回退） |
| 运行时 CSS 解析 | `css.rs`（1,307 行） | **已删除** | 结构化 JSON `ThemeConfig`；`custom.css` 仅透传 PDF 导出 |
| 原生文件对话框 | `dialogs.rs`（577 行 COM / `osascript`） | **已删除** | 统一走 GPUI 异步 `prompt_for_paths` / `prompt_for_new_path` |
| Arke 集成 | 默认自动调用（1.5s 子进程） | 默认关闭（可选开关） | **已完全移除**（删除 `arke.rs` 与直接 `windows` 依赖） |
| 窗口模式 | 单窗口 | 单窗口 | **多窗口**（打开 `.md` 默认新开窗口，空白窗口复用） |
| Release 优化等级 | `opt-level = "s"` | **`opt-level = 3`** | **`opt-level = 3`** |
| 源码规模 | 15 个 `src/*.rs` + `build.rs` | 17 个 `src/*.rs` + `build.rs` | **17 个 `src/*.rs` + `build.rs`**（删除 `arke.rs`，新增 `ui/scrollbar.rs`） |
| 自动化测试 | 35 项 | 28 项（0 警告） | **28 项（0 警告）**（含多窗口、UTF-8 切片、跨公式选区、IME、PDF） |

---

## 2. 总体分层架构

```mermaid
flowchart TD
    Entry["main.rs (平台后端 / on_open_urls / Ctrl+N / 多窗口生命周期)"] --> UI["ui/mod.rs (MarkItApp 状态机 / 多窗口 / 防抖后台解析 / 双向同步)"]

    subgraph UISub["界面子模块 (src/ui/)"]
        Titlebar["titlebar.rs (34px 单栏顶栏 / 点击路径复制 / 12×12 自绘 SVG 窗控)"]
        Outline["outline.rs (全模式目录侧栏 / ListState / 自适应换行 / 可调宽)"]
        Scrollbar["scrollbar.rs (ListState 竖向进度滚动条 / 点击跳转与拖拽)"]
        Modals["modals.rs (新建/新开窗口菜单 / 主题设置 / PDF CSS / 查找 / 未保存确认)"]
    end

    subgraph Core["核心引擎层"]
        Doc["document.rs (AST / outline / section_for_byte / 无损保存)"]
        Reader["reader.rs (ListState 虚拟滚动 / InlineFlowElement 混排 / 自适应表格)"]
        Editor["editor.rs (ListState 软换行编辑 / WrappedLine 语法底色 / IME)"]
        Syntax["syntax.rs (行状态机 / SyntaxCache 增量缓存 / GitHub 双色板)"]
        Sel["selection.rs (DocSelection 跨公式选区 / 有序 HitRegistry)"]
        Math["math.rs (RaTeX 无色 SVG 缓存 / GPU 动态着色)"]
        Media["media.rs (黑罩无按钮看图器 / ClipboardItem::new_image)"]
        Theme["theme.rs (ThemeConfig JSON / 4 套预设 / ResolvedTheme)"]
        Pdf["pdf.rs (ResolvedTheme 基线样式 + custom.css 透传 -> 无头浏览器)"]
    end

    subgraph Platform["持久化"]
        Settings["settings.rs (Markit settings.json / custom.css / 旧目录迁移)"]
        Recent["recent.rs (recent.json 最近 15 份文档)"]
    end

    UI --> Titlebar
    UI --> Outline
    UI --> Scrollbar
    UI --> Modals
    UI --> Doc
    UI --> Reader
    UI --> Editor
    UI --> Sel
    UI --> Media
    UI --> Theme
    UI --> Pdf
    UI --> Settings
    UI --> Recent
    Editor --> Syntax
    Reader --> Math
    Reader --> Media
    Reader --> Sel
    Reader --> Scrollbar
    Editor --> Scrollbar
    Pdf --> Math
```

---

## 3. 源码模块职责明细

| 文件 | 大小 | 行数 | 核心职责 |
| --- | ---: | ---: | --- |
| `src/main.rs` | 7.0 KB | 157 | 按平台创建 `WindowsPlatform` / `MacPlatform` / Linux 后端；`on_open_urls` 管道多窗口打开文件；绑定 `Ctrl+N`/`⌘N` |
| `src/ui/mod.rs` | 66.0 KB | 1,673 | `MarkItApp` 控制器、`open_markit_window` 多窗口入口、左预览右编辑分屏、防抖后台解析、防回声同步、点击复制路径、新建/保存路由 |
| `src/ui/modals.rs` | 47.0 KB | 1,177 | `FindInput`（支持 IME）、`文件` 菜单（合并「新建 / 新开窗口」）、宽度菜单、无 Arke 主题与设置弹窗、未保存弹窗、右键菜单 |
| `src/ui/titlebar.rs` | 9.7 KB | 222 | 34 px 单栏自绘顶栏：点击居中路径复制完整地址；4 枚 `12×12` 手绘单色 SVG 窗口按钮（统一 `34×26 px`） |
| `src/ui/outline.rs` | 4.5 KB | 111 | `ListState` 虚拟化目录面板，全模式可用，移除截断并启用自适应换行（拖拽调宽时自动 `remeasure`） |
| `src/ui/scrollbar.rs` | 3.7 KB | 102 | 通用 `ListState` 竖向进度滚动条（自动隐藏、点击轨道跳转、滑块拖拽），正确适配 GPUI 滚动符号约定 |
| `src/reader.rs` | 63.2 KB | 1,740 | `ListState` 变高渲染、`InlineFlowElement`（`shape_text` + `paint_svg` 内联混排无强换行）、自适应列宽表格（移除单元格裁剪、上限提至 `340×zoom`） |
| `src/editor.rs` | 50.1 KB | 1,303 | `ListState` 变高软换行多行编辑器、`WrappedLine::paint_background` 完整语法底色、多行选区、`EntityInputHandler` 中文/Emoji IME、撤销/重做 |
| `src/syntax.rs` | 31.3 KB | 938 | GitHub Light / Dark 双色板行内词法与行状态机、`SyntaxCache` 增量缓存（避免词内下划线误斜体） |
| `src/selection.rs` | 20.4 KB | 588 | 文档级 `(section_ix, segment_ix, byte_offset)` 选区与有序 `Vec<HitEntry>` `HitRegistry`（新增 `HitTarget::ShapedSlice`） |
| `src/math.rs` | 4.1 KB | 115 | RaTeX 生成**颜色无关** SVG 字节缓存（GPU 端按主题动态着色）；`render_svg_colored` 供 PDF 内联输出 |
| `src/media.rs` | 13.7 KB | 372 | 本地图片路径与扩展名白名单校验、`ClipboardItem::new_image`、无按钮半透明黑罩 `ImageViewer` |
| `src/theme.rs` | 16.6 KB | 533 | 可序列化 `ThemeConfig` 与 4 套预设（默认浅色 / 柔和浅色 / 暖纸阅读 / 深色夜间），产出 `ResolvedTheme` 与 `SyntaxPalette` |
| `src/settings.rs` | 8.7 KB | 248 | `Markit` 配置目录的 `settings.json` 与 `custom.css`（兼容迁移旧配置目录，无 Arke 字段） |
| `src/document.rs` | 11.7 KB | 346 | `pulldown-cmark` AST 解析、`outline` 提取、`section_for_byte` 二分定位、BOM/CRLF 无损保存与外部冲突保护 |
| `src/pdf.rs` | 27.3 KB | 768 | 基于 `ResolvedTheme` 生成 HTML5 + 矢量公式 SVG + Base64 图片 + 原样 `custom.css`，调用无头 Edge/Chrome/Brave 导出 A4 PDF |
| `src/recent.rs` | 2.2 KB | 64 | 持久化最近打开的 15 份文档路径 |
| `build.rs` | 9.8 KB | 237 | Windows `VERSIONINFO` + `.ico` + `PerMonitorV2`/`Common-Controls v6` manifest（无 `windres` 的 GNU 环境内置纯 Rust COFF `.rsrc$01` 回退） |

---

## 4. v0.8.1 关键设计改进（保持 GPUI 0.3.0 架构不变）

1. **行内混排引擎 `InlineFlowElement`**：
   - 使用 `window.request_measured_layout` + `text_system().shape_text(...)` + `ShapedLine::paint_background` / `paint` + `window.paint_svg(...)` 将文字与行内 SVG 公式放在同一文本流中自动折行，彻底消除公式后强制换行和右侧文字截断。
   - 配合 `HitTarget::ShapedSlice` 与 `window.on_mouse_event`，支持跨换行片段的拖选复制、公式右键复制 LaTeX 与链接点击。
2. **自适应列宽浅灰线框表格**：
   - 移除单元格 `.overflow_hidden()` 裁剪，提升首选列宽上限至 `340.0 * zoom`，确保多列科研表格第一列长标题与表头公式完整呈现。
3. **双侧竖向进度滚动条 `src/ui/scrollbar.rs`**：
   - 统一封装 GPUI `ListState` 滚动条组件（处理 `max_offset_for_scrollbar().y` 为正、`scroll_px_offset_for_scrollbar().y` 为负的符号约定），支持自动隐藏、点击跳转与拖拽，接入阅读预览与编辑器两侧。
4. **左预览右软换行编辑分屏**：
   - 同步预览切换为左侧实时预览、右侧编辑器；编辑器由定高行改为变高 `ListState` + `WrappedLine` 软换行，并调用 `wrapped.paint_background(...)` 完整恢复代码块、行内代码与公式背景着色。
5. **多窗口与合并「新建 / 新开窗口」**：
   - 文件菜单合并为「新建 / 新开窗口」（统一快捷键 `Ctrl+N` / `⌘N`）；未命名文档按 `Ctrl+S` 自动拉起原生另存为弹窗。
   - 双击或打开已有 `.md` 默认新开独立窗口，仅当当前窗口完全空白、未修改且处于阅读模式时复用。
6. **顶栏细节与完全去 Arke 化**：
   - 居中文件路径点击即复制完整路径；窗口最小化/最大化/还原/关闭改为统一 `34×26 px` 按钮与自绘 `12×12` 单色 SVG 图标。
   - 删除 `src/arke.rs`、设置界面 Arke 开关及 `Cargo.toml` 直接 `windows` crate 依赖。

---

## 5. 本地构建说明

### Windows（GNU 工具链，无 Visual Studio / `fxc.exe` 环境）

1. 通过 `d3dcompiler_47.dll` 预编译 `gpui_renderer_d3d11 0.3.0` 的 16 个 `.cso` 着色器至目录并设置 `GPUI_SHADERS_DIR`。
2. `build.rs` 在检测到无 `windres` 时自动生成纯 Rust AMD64 COFF `.rsrc$01` 对象嵌入 `RT_MANIFEST`（确保 `comctl32.dll` v6 的 `TaskDialogIndirect` 正常加载）。

```powershell
$env:PATH = "$env:LOCALAPPDATA\MarkdownReaderRust\binutils\mingw64\bin;$env:PATH"
$env:RUSTUP_TOOLCHAIN = "stable-x86_64-pc-windows-gnu"
$env:CARGO_TARGET_DIR = "$env:LOCALAPPDATA\MarkdownReaderRust\target"
$env:GPUI_SHADERS_DIR = "$env:LOCALAPPDATA\MarkdownReaderRust\gpui-shaders-030"

cargo test --locked
cargo build --release --locked
```

### CI/CD（`.github/workflows/release.yml`）

- 推送 `v*` 标签自动在 `windows-latest`（MSVC + `fxc.exe` + `rc.exe` + Inno Setup 6）与 `macos-15-intel`（交叉编译 `arm64` + `x86_64` Universal DMG）上并发执行测试并发布 Release。
