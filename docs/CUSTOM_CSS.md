# Markit 自定义 CSS 指南（PDF 导出）

> **重要说明**：Markit 自 `v0.8.0` 起改用 **GPUI 0.3.0** 原生 GPU 渲染。阅读与编辑界面通过「外观与设置」面板中的**结构化 JSON 主题配置**（`settings.json`）实时渲染，不再在软件内运行 CSS 解析器。`custom.css` 会**原样注入到「导出为 PDF」生成的 HTML 文档中**（位于内置基线 `<style>` 之后，以 `<style id="custom-css">` 加载），因此支持完整的浏览器打印 CSS 与 `@page` 规则。

---

## 1. 配置文件位置与启用方式

| 平台 | `custom.css` 默认路径 |
| --- | --- |
| **Windows** | `%LOCALAPPDATA%\Markit\custom.css` |
| **macOS** | `~/Library/Application Support/Markit/custom.css` |
| **Linux** | `${XDG_CONFIG_HOME:-~/.config}/Markit/custom.css` |

使用步骤：

1. 点击右上角调色板图标打开 **外观与设置**。
2. 在 **PDF 导出附加 CSS** 一栏点击 **已关闭 → 已启用**。
3. 点击 **打开 custom.css**（首次点击会自动生成默认示例文件），编辑并保存。
4. 回到 Markit 点击 **重新加载**。
5. 使用 **文件 → 导出为 PDF…**（`Ctrl+Shift+P` / `⇧⌘P`）即可生效。

---

## 2. 导出 HTML DOM 结构与选择器对照

`src/pdf.rs` 生成的 HTML 结构如下：

```html
<!DOCTYPE html>
<html lang="zh-CN">
<head>
  <meta charset="utf-8">
  <title>文档标题</title>
  <style>/* 内置基线主题样式 */</style>
  <style id="custom-css">/* 你的 custom.css */</style>
</head>
<body>
  <main>
    <h1>…</h1>
    <p>… <code>…</code> <a href="…">…</a> <span class="math-inline"><svg>…</svg></span></p>
    <blockquote><p>…</p></blockquote>
    <ul><li><span class="task-box">☑</span> 任务项</li></ul>
    <ol start="1"><li>有序项</li></ol>
    <pre><code class="language-rust">…</code></pre>
    <div class="mermaid-diagram"><svg>…</svg></div>
    <div class="math-display"><svg>…</svg></div>
    <table>
      <thead><tr><th>列 1</th><th style="text-align:right">列 2</th></tr></thead>
      <tbody><tr><td>值 1</td><td style="text-align:right">2</td></tr></tbody>
    </table>
    <p><img src="data:image/png;base64,..." alt="图片说明"></p>
    <hr>
    <div class="footnote"><span class="footnote-label">[1]</span><p>脚注内容</p></div>
  </main>
</body>
</html>
```

常用选择器参考：

| 选择器 | 对应元素 | 内置默认关键样式 |
| --- | --- | --- |
| `@page` | 打印纸张与页边距 | `size: A4; margin: 18mm 16mm;` |
| `body` | 整篇文档 | 当前主题字体、字号、行高、文字色、纸张背景 |
| `main` | 正文版心容器 | 非满宽时 `max-width: <设定值>px; margin: 0 auto;` |
| `h1` – `h6` | 一至六级标题 | `font-weight: 700; line-height: 1.25; break-after: avoid;` |
| `p` | 段落 | `margin: 0 0 <段距>px;` |
| `a` | 超链接 | 主题强调色，无下划线 |
| `blockquote` | 引用块 | 左竖线 `3px`、圆角背景、`break-inside: avoid;` |
| `code` | 行内代码 | 等宽字体、`0.875em`、浅底色圆角 |
| `pre` / `pre code` | 代码块 | 等宽字体、`white-space: pre-wrap;`、`break-inside: avoid;` |
| `pre code.language-*` | 指定语言代码块 | 例如 `pre code.language-rust`、`pre code.language-python` |
| `table`, `th`, `td` | 表格及单元格 | 100% 宽度、`border-collapse: collapse;`、浅灰 `1px` 线框 |
| `thead` / `tr` | 表头与行 | `thead` 跨页重复，`tr` 避免页中断行 |
| `hr` | 分隔线 | `1px` 实线 |
| `img` | 本地/网络图片 | `max-width: 100%; border-radius: 5px; break-inside: avoid;` |
| `.math-inline svg` | 行内 LaTeX 公式 | `display: inline-block; vertical-align: middle;` |
| `.math-display` / `.math-display svg` | 独立块级 LaTeX 公式 | 居中，`break-inside: avoid;` |
| `.mermaid-diagram` / `.mermaid-diagram svg` | Mermaid 矢量图 | 居中，`max-width: 100%; break-inside: avoid;` |
| `.task-box` | 任务列表勾选框 | `☑` / `☐`，强调色加粗 |
| `.footnote` / `.footnote-label` | 脚注定义与标签 | `0.9em`，柔和灰 |
| `ul`, `ol`, `li` | 无序/有序列表 | 左缩进 `24px`，项距 `4px` |

---

## 3. 四套即贴即用打印模板

### 模板 A：学术论文风（衬线正文 + 三线表 + 紧凑公式）

```css
@page {
  size: A4;
  margin: 22mm 20mm 22mm 20mm;
}

body {
  font-family: "Times New Roman", "Songti SC", "SimSun", "Noto Serif CJK SC", serif;
  font-size: 11pt;
  line-height: 1.6;
  color: #1a1a1a;
  background: #ffffff;
}

main {
  max-width: 100%;
}

h1 {
  font-size: 18pt;
  text-align: center;
  margin-bottom: 12pt;
}

h2 {
  font-size: 13.5pt;
  margin-top: 16pt;
  border-bottom: 0.75pt solid #cbd5e1;
  padding-bottom: 3pt;
}

p {
  text-align: justify;
  margin-bottom: 8pt;
}

/* 学术三线表 */
table {
  border-top: 1.5pt solid #111827;
  border-bottom: 1.5pt solid #111827;
}
th, td {
  border: none;
  padding: 5pt 8pt;
}
thead tr {
  border-bottom: 0.75pt solid #111827;
}

.math-display, .mermaid-diagram {
  margin: 12pt 0;
}
```

### 模板 B：紧凑技术报告（适合多表/长报告省纸打印）

```css
@page {
  size: A4;
  margin: 12mm 12mm;
}

body {
  font-size: 12.5px;
  line-height: 1.48;
}

main {
  max-width: 100%;
}

h1 { font-size: 1.65em; color: #1e3a8a; border-bottom: 2px solid #2563eb; padding-bottom: 4px; }
h2 { font-size: 1.28em; color: #1e40af; margin-top: 14px; }
h3 { font-size: 1.08em; margin-top: 10px; }

p, ul, ol, pre, table, blockquote {
  margin-bottom: 8px;
}

table th {
  background: #f1f5f9;
}
table th, table td {
  padding: 4px 7px;
  font-size: 11.5px;
}

.mermaid-diagram svg {
  max-height: 220px;
}
```

### 模板 C：公文 / 归档清晰版（稳重黑灰 + 明显留白）

```css
@page {
  size: A4;
  margin: 26mm 24mm;
}

body {
  font-family: "FangSong", "仿宋", "STFangsong", "Microsoft YaHei", serif;
  font-size: 14pt;
  line-height: 1.8;
  color: #111111;
  background: #ffffff;
}

main {
  max-width: 100%;
}

h1 {
  font-family: "SimHei", "黑体", "PingFang SC", sans-serif;
  font-size: 20pt;
  text-align: center;
  margin-bottom: 18pt;
}

h2 {
  font-family: "SimHei", "黑体", "PingFang SC", sans-serif;
  font-size: 15pt;
  margin-top: 16pt;
}

blockquote {
  background: #f8f8f8;
  border-left: 3pt solid #555555;
}

a {
  color: #111111;
  text-decoration: underline;
}
```

### 模板 D：代码与架构手册（突出代码块与 Mermaid 图）

```css
@page {
  size: A4 landscape;
  margin: 14mm 14mm;
}

body {
  font-size: 13.5px;
  line-height: 1.55;
}

main {
  max-width: 100%;
}

pre {
  background: #f6f8fa;
  border: 1px solid #d0d7de;
  border-radius: 6px;
  padding: 10px 12px;
  font-size: 12px;
}

.mermaid-diagram {
  background: #ffffff;
  border: 1px solid #e2e8f0;
  border-radius: 8px;
  padding: 10px;
}

/* 在每个一级标题前强制换页（第一个除外） */
h1:not(:first-of-type) {
  break-before: page;
}
```

---

## 4. 常见问题排查

- **修改了 `custom.css` 但导出的 PDF 没变化**
  - 确认「外观与设置 → PDF 导出附加 CSS」状态为 **已启用**。
  - 保存文件后务必点击 **重新加载** 再导出。
- **背景色或表头底色没有打印出来**
  - 内置样式已开启 `-webkit-print-color-adjust: exact; print-color-adjust: exact;`。如果覆盖了 `*` 规则，请保留这两个属性。
- **安全与 `</style` 转义**
  - 导出时会把 CSS 中的 `</style` 自动转义为 `<\/style`，防止意外闭合 `<style>` 标签。
- **Mermaid 图或大表格被分页劈开**
  - 为容器设置 `break-inside: avoid;`（内置已为 `.mermaid-diagram`、`.math-display`、`pre`、`tr` 开启）。如果图表过高超出单页，可用 `.mermaid-diagram svg { max-height: 240mm; }` 限制高度。
- **提示未检测到浏览器**
  - Markit PDF 导出复用系统已安装的 **Edge / Chrome / Chromium / Brave** 无头打印，不捆绑 Chromium。Linux 下支持 `google-chrome`、`google-chrome-stable`、`microsoft-edge`、`chromium`、`chromium-browser` 与 `brave-browser`。
