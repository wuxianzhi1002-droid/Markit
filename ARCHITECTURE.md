# Markit 软件架构文档（v0.9.1 · GPUI 0.3.0）

> 独立仓库：`https://github.com/wuxianzhi1002-droid/Markit`（默认分支：`main`）
>
> 本版基于 GPUI 0.3.0 原生 GPU 渲染架构，在 v0.9.0 基础上为 `gpui_platform_macos` 启用 `font-kit` 特性以修复 macOS CoreText 文字渲染（新增 `tests/macos_text_system.rs` CI 实测），此前已合入**多标签页（`TabState`）**、**纯 Rust Mermaid 渲染（`src/mermaid.rs`）**、**纯图标顶栏（110%）与原生 Tooltip**、**统一视图模式下拉与左右互换**、**悬停式最近打开管理子菜单**、**480 px 窄版外观与设置弹窗（色块卡片 + 本机字体搜索选择 + 实时阅读/源码预览）**、**分平台文件关联（`src/assoc.rs`）**以及 **[docs/CUSTOM_CSS.md](docs/CUSTOM_CSS.md)**。

---

## 1. 项目概述与核心指标

**Markit** 是一款以**阅读优先**为目标的跨平台原生 Markdown 桌面阅读与编辑器，基于纯 Rust + **GPUI 0.3.0** 构建（Windows D3D11 + DirectWrite，macOS Metal + CoreText，Linux `wgpu` + Wayland/X11 + Fontconfig），**不捆绑 Electron、Chromium、WebView2 或内置中文字体包**。

| 指标 | v0.7.0（egui） | v0.8.0（GPUI） | v0.8.1（Markit 独立仓库） | v0.9.0（当前） |
| --- | --- | --- | --- | --- |
| GUI 渲染框架 | `eframe 0.38.1` + `egui` | `gpui 0.3.0` + 平台原生后端 | `gpui 0.3.0` + 平台原生后端 | `gpui 0.3.0` + 平台原生后端（含 Linux `wgpu`） |
| 内置中文字体 | **11.8 MiB**（`ReaderHan-*.ttf.z`） | **0 B（已删除）** | **0 B**（DirectWrite / CoreText 原生中文回退） | **0 B**（系统原生字体 + `FontFallbacks` 混排） |
| 运行时 CSS 解析 | `css.rs`（1,307 行） | **已删除** | 结构化 JSON `ThemeConfig`；`custom.css` 仅透传 PDF 导出 | 结构化 `ThemeConfig`（中文/西文/代码字体与统一字号）；`custom.css` 仅透传 PDF |
| 原生文件对话框 | `dialogs.rs`（577 行 COM / `osascript`） | **已删除** | 统一走 GPUI 异步 `prompt_for_paths` / `prompt_for_new_path` | 同左 |
| Arke 集成 | 默认自动调用（1.5s 子进程） | 默认关闭（可选开关） | **已完全移除**（删除 `arke.rs` 与直接 `windows` 依赖） | **已完全移除** |
| 窗口模式 | 单窗口 | 单窗口 | **打开复用当前窗口，仅「新建」开新窗口**（带未保存保护） | **多标签页（`TabState`）+ `Ctrl+T` 新标签 + `Ctrl+N` 新窗口** |
| 图表渲染 | 源码显示 | 源码显示 | 源码显示 | **纯 Rust `mermaid-rs-renderer`（SVG + PDF 内联）** |
| Release 优化等级 | `opt-level = "s"` | **`opt-level = 3`** | **`opt-level = 3`** | **`opt-level = 3`** |
| 源码规模 | 15 个 `src/*.rs` + `build.rs` | 17 个 `src/*.rs` + `build.rs` | **17 个 `src/*.rs` + `build.rs`**（删除 `arke.rs`，新增 `ui/scrollbar.rs`） | **19 个 `src/*.rs` + `build.rs`**（新增 `mermaid.rs`、`assoc.rs`） |
| 自动化测试 | 35 项 | 28 项（0 警告） | **31 项（0 警告）**（含打开复用/未保存保护、目录层级、视口命中测试、文件名优先缩略） | **38 项（0 警告）** |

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
| `src/mermaid.rs` | 新增 | — | `mermaid-rs-renderer`（`default-features = false`）纯 Rust SVG 渲染与缓存，支持浅/深色主题与 CJK 字体栈 |
| `src/assoc.rs` | 新增 | — | 分平台文件关联：Windows 免管理员 HKCU `reg.exe` + `RegisteredApplications`、Linux XDG MIME XML + `xdg-mime`、macOS UTI 引导 |
| `docs/CUSTOM_CSS.md` | 新增 | — | PDF 导出 DOM 与选择器参考、4 套即贴即用打印模板及排查指南 |
| `src/main.rs` | 7.0 KB | — | 按平台创建后端；`on_open_urls` 管道打开文件；绑定 `Ctrl+T`/`Ctrl+W`/`Ctrl+Tab`/`Ctrl+N` 等快捷键 |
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

## 4. v0.9.0 外观设置与字体引擎细节

1. **结构化字体回退（`src/theme.rs`、`src/settings.rs`）**：
   - `ThemeConfig` 新增 `cjk_font` 与 `latin_font`（均使用 `#[serde(default)]` 向后兼容旧 `settings.json`，旧 `body_font` 自动兼容迁移至 `cjk_font`），保留 `mono_font`；`ResolvedTheme.code_size` 统一取 `cfg.body_size`。
   - 通过 `ResolvedTheme::body_font_spec` / `mono_font_spec` 与 GPUI `FontFallbacks::from_fonts` 构造西文/中文/代码混排回退链，并由 `SourceEditor`、`reader.rs`、`outline.rs` 与弹窗预览卡片复用。
2. **480 px 窄版外观与设置弹窗（`src/ui/modals.rs`、`src/ui/mod.rs`）**：
   - 移除冗余说明文案，采用 4 套可视化主题色块卡片 + 顶部「恢复默认」；下方左右对齐「字体」（基于 `window.text_system().all_font_names()` 缓存与关键字搜索）与「字号」（正文字号 / 行高 / 段距）；内置可切换「阅读 / 源码」的全宽实时预览卡片。
   - 图标体系（`src/ui/titlebar.rs`、`src/ui/modals.rs`）统一按 110% 比例缩放。
3. **PDF 导出字体栈同步（`src/pdf.rs`）**：
   - 将用户选定的 `latin_font`、`cjk_font` 与 `mono_font` 分别前置到 PDF 正文与代码块 `font-family` 栈首位，启用 `custom.css` 时仍保留最高覆盖优先级。

---

## 5. v0.8.3 Linux 桌面发布与打包

1. **`gpui_platform_linux` 双后端支持**：
   - 使用 Wayland 与 X11 默认双特性与 `gpui_renderer_wgpu`（Vulkan/EGL），`WindowOptions` 统一设置 `app_id = "markit"`，Linux 下内嵌 `assets/markit-icon.png` 作为 X11 窗口图标。
   - `pdf.rs` 扩展 Linux `PATH` 探测：`google-chrome`、`google-chrome-stable`、`microsoft-edge`、`chromium`、`chromium-browser`、`brave-browser`。
2. **打包脚本 `installer/build-linux.sh`**：
   - 在 `ubuntu-22.04`（glibc 2.35）构建并输出 `Markit-<ver>-linux-x86_64.deb`（`dpkg-shlibdeps` 自动计算依赖并补充 `libvulkan1 | libegl1`，安装 `/usr/bin/Markit`、`markit` 软链、`markit.desktop`、128/256/512 hicolor 图标与 `postinst`/`postrm`）以及便携版 `Markit-<ver>-linux-x86_64.tar.gz`（内置用户级 `install.sh`）。

## 6. v0.8.1 → v0.8.2 关键设计改进（保持 GPUI 0.3.0 架构不变）

1. **打开文件复用当前窗口，仅「新建」开新窗口**：
   - `PendingAction` 扩展为 `Close` / `OpenDialog` / `OpenPath(PathBuf)`；打开菜单、最近记录、拖拽和系统关联打开（`on_open_urls`）统一走当前窗口并受未保存确认保护；`Ctrl+N` / `⌘N`（`新建 / 新开窗口`）始终打开新的独立编辑窗口。
2. **目录层级字号 / 字重 / 色调区分**：
   - `outline_item_style(depth, outline_width)` 为 H1–H6 定义递减字号（15.0 → 10.8 px）、字重（Bold → Semibold → Medium → Normal）、色调与窄宽度缩进上限，同时保持自适应换行。
3. **修复全屏与空白处拖选跳转到文末**：
   - `HitRegistry` 增加 `begin_frame(viewport)` 按帧清理与视口裁剪（通过 `HitRegistryReset`、`SectionHitScope` 与 `TextHitRecorder` 在 `prepaint` 阶段注册，避免 GPUI overdraw 测量污染）。
   - 空白区 `hit_test` 改为先精确命中、再按 `(dy, dx)` 字典序匹配同行最近可见片段，并将编辑器 `line_layouts` 改为 `EditorLayoutReset` 按帧清空，同时补充 `pressed_button` 与 `on_mouse_up_out` 防护。
4. **最近打开与顶栏路径优先保留文件名**：
   - `document.rs` 新增 `short_parent_dir` 与 `short_path_keep_filename`；`render_file_menu` 将最近打开改为双行显示（首行完整文件名、次行缩略父目录），动态按窗口高度限制条目数。
5. **延续 v0.8.1 基础能力**：
   - `InlineFlowElement` 行内混排、自适应浅灰线框表格、`scrollbar.rs` 双侧竖向滚动条、左预览右软换行编辑分屏、统一 `34×26 px` 自绘 SVG 窗口控制按钮、彻底去 Arke 化。

---

## 7. 本地构建说明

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

- 推送 `v*` 标签自动在 `windows-latest`（MSVC + `fxc.exe` + `rc.exe` + Inno Setup 6）、`macos-15-intel`（交叉编译 `arm64` + `x86_64` Universal DMG）与 `ubuntu-22.04`（glibc 2.35 + Wayland/X11 + `.deb` / `.tar.gz`）上并发执行测试并发布 Release。
