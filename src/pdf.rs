use crate::{
    document::{Node, Section},
    math,
    media::Picture,
    theme::{ResolvedTheme, rgb_hex},
};
use atomicwrites::{AllowOverwrite, AtomicFile};
use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Tag};
use regex::{Regex, RegexBuilder};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        LazyLock,
        atomic::{AtomicU64, Ordering},
    },
};
use url::Url;

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

static HTML_IMAGE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)<img\b[^>]*?\bsrc\s*=\s*(?:"([^"]+)"|'([^']+)')[^>]*>"#)
        .expect("valid img regex")
});

static CLOSING_STYLE: LazyLock<Regex> = LazyLock::new(|| {
    RegexBuilder::new(r"</style")
        .case_insensitive(true)
        .build()
        .expect("valid closing style regex")
});

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn find_browser() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    #[cfg(windows)]
    {
        for env_key in ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"] {
            if let Some(root) = std::env::var_os(env_key) {
                let root = PathBuf::from(root);
                candidates.push(root.join(r"Microsoft\Edge\Application\msedge.exe"));
            }
        }
        for env_key in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            if let Some(root) = std::env::var_os(env_key) {
                let root = PathBuf::from(root);
                candidates.push(root.join(r"Google\Chrome\Application\chrome.exe"));
            }
        }
        for env_key in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            if let Some(root) = std::env::var_os(env_key) {
                let root = PathBuf::from(root);
                candidates.push(root.join(r"BraveSoftware\Brave-Browser\Application\brave.exe"));
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        let mut app_roots = vec![PathBuf::from("/Applications")];
        if let Some(home) = std::env::var_os("HOME") {
            app_roots.push(PathBuf::from(home).join("Applications"));
        }
        for root in app_roots {
            candidates.push(root.join("Google Chrome.app/Contents/MacOS/Google Chrome"));
            candidates.push(root.join("Microsoft Edge.app/Contents/MacOS/Microsoft Edge"));
            candidates.push(root.join("Brave Browser.app/Contents/MacOS/Brave Browser"));
            candidates.push(root.join("Chromium.app/Contents/MacOS/Chromium"));
        }
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        let names: &[&str] = if cfg!(windows) {
            &["msedge.exe", "chrome.exe", "chromium.exe"]
        } else {
            &[
                "google-chrome",
                "google-chrome-stable",
                "microsoft-edge",
                "chromium",
                "chromium-browser",
                "brave-browser",
            ]
        };
        for dir in std::env::split_paths(&path_var) {
            for name in names {
                candidates.push(dir.join(name));
            }
        }
    }
    candidates.into_iter().find(|path| path.is_file())
}

pub fn export_pdf(
    dest: &Path,
    doc_path: &Path,
    title: &str,
    sections: &[Section],
    custom_css: Option<&str>,
    content_width: Option<f32>,
    theme: &ResolvedTheme,
) -> Result<PathBuf, String> {
    let browser = find_browser().ok_or_else(|| {
        "未检测到 Microsoft Edge、Google Chrome、Chromium 或 Brave，无法导出 PDF。请先安装其中一个浏览器。"
            .to_owned()
    })?;
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let temp_dir =
        std::env::temp_dir().join(format!("md-reader-pdf-{}-{seq}", std::process::id()));
    let profile_dir = temp_dir.join("profile");
    fs::create_dir_all(&profile_dir).map_err(|error| format!("无法创建临时目录：{error}"))?;
    let _guard = TempDirGuard(temp_dir.clone());

    let html = build_html(doc_path, title, sections, custom_css, content_width, theme);
    let html_path = temp_dir.join("doc.html");
    let out_pdf = temp_dir.join("out.pdf");
    fs::write(&html_path, html.as_bytes())
        .map_err(|error| format!("无法写入临时 HTML 文件：{error}"))?;

    let html_url =
        Url::from_file_path(&html_path).map_err(|()| "无法构建临时 HTML 地址。".to_owned())?;

    let mut command = Command::new(&browser);
    command
        .arg("--headless")
        .arg("--disable-gpu")
        .arg("--no-first-run")
        .arg("--no-default-browser-check")
        .arg("--disable-extensions")
        .arg("--no-pdf-header-footer")
        .arg("--allow-file-access-from-files")
        .arg(format!("--user-data-dir={}", profile_dir.display()))
        .arg(format!("--print-to-pdf={}", out_pdf.display()))
        .arg(html_url.as_str());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }

    let output = command
        .output()
        .map_err(|error| format!("无法启动浏览器生成 PDF：{error}"))?;

    if !out_pdf.is_file() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        return Err(if detail.is_empty() {
            format!("导出 PDF 失败（浏览器退出码 {:?}）。", output.status.code())
        } else {
            format!("导出 PDF 失败：{detail}")
        });
    }

    let pdf_bytes = fs::read(&out_pdf).map_err(|error| format!("无法读取生成的 PDF：{error}"))?;
    if !pdf_bytes.starts_with(b"%PDF-") {
        return Err("生成的 PDF 文件无效。".to_owned());
    }

    if let Some(parent) = dest.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|error| format!("无法创建目标文件夹：{error}"))?;
    }
    AtomicFile::new(dest, AllowOverwrite)
        .write(|file| file.write_all(&pdf_bytes))
        .map_err(|error| format!("无法保存 PDF 文件：{error}"))?;

    Ok(dest.to_path_buf())
}

pub fn build_html(
    doc_path: &Path,
    title: &str,
    sections: &[Section],
    custom_css: Option<&str>,
    content_width: Option<f32>,
    theme: &ResolvedTheme,
) -> String {
    let mut body = String::new();
    for section in sections {
        write_block(&mut body, doc_path, &section.node, theme);
        body.push('\n');
    }

    let width_rule = content_width
        .map(|w| format!("max-width: {:.0}px; margin: 0 auto;", w.clamp(420.0, 1600.0)))
        .unwrap_or_else(|| "max-width: 100%;".to_owned());

    let custom_block = custom_css
        .map(str::trim)
        .filter(|css| !css.is_empty())
        .map(|css| {
            let safe = CLOSING_STYLE.replace_all(css, r"<\/style");
            format!("\n<style id=\"custom-css\">\n{safe}\n</style>")
        })
        .unwrap_or_default();

    let paper = rgb_hex(theme.paper_rgb);
    let text = rgb_hex(theme.text_rgb);
    let strong = rgb_hex(theme.strong_rgb);
    let muted = rgb_hex(theme.muted_rgb);
    let accent = rgb_hex(theme.accent_rgb);
    let line = rgb_hex(theme.line_rgb);
    let table_border = rgb_hex(theme.table_border_rgb);
    let code_bg = rgb_hex(theme.code_bg_rgb);
    let code_text = rgb_hex(theme.code_text_rgb);
    let quote_bg = rgb_hex(theme.quote_bg_rgb);
    let quote_border = rgb_hex(theme.quote_border_rgb);

    let body_font_stack = pdf_body_font_stack(theme);
    let mono_font_stack = pdf_mono_font_stack(theme);

    format!(
        r#"<!DOCTYPE html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<title>{title}</title>
<style>
@page {{
  size: A4;
  margin: 18mm 16mm;
}}
* {{
  box-sizing: border-box;
  -webkit-print-color-adjust: exact;
  print-color-adjust: exact;
}}
body {{
  font-family: {body_font_stack};
  font-size: {body_size:.1}px;
  line-height: {line_height:.2};
  color: {text};
  background: {paper};
  margin: 0;
  padding: 0;
}}
main {{
  {width_rule}
}}
h1, h2, h3, h4, h5, h6 {{
  color: {strong};
  font-weight: 700;
  line-height: 1.25;
  margin: 1.1em 0 0.5em;
  break-after: avoid;
}}
h1 {{ font-size: 2em; margin-top: 0; }}
h2 {{ font-size: 1.5em; }}
h3 {{ font-size: 1.25em; }}
h4 {{ font-size: 1.05em; }}
h5 {{ font-size: 1em; }}
h6 {{ font-size: 0.94em; }}
p {{ margin: 0 0 {para_gap:.1}px; }}
a {{ color: {accent}; text-decoration: none; }}
blockquote {{
  margin: 0 0 {para_gap:.1}px;
  padding: 9px 15px;
  background: {quote_bg};
  border-left: 3px solid {quote_border};
  border-radius: 6px;
  break-inside: avoid;
}}
blockquote > :last-child {{ margin-bottom: 0; }}
code {{
  font-family: {mono_font_stack};
  font-size: 1em;
  background: {code_bg};
  color: {code_text};
  padding: 1px 4px;
  border-radius: 4px;
}}
pre {{
  font-family: {mono_font_stack};
  font-size: {code_size:.1}px;
  line-height: 1.5;
  background: {code_bg};
  color: {text};
  padding: 13px;
  border-radius: 6px;
  overflow-x: auto;
  white-space: pre-wrap;
  word-break: break-word;
  margin: 0 0 {para_gap:.1}px;
  break-inside: avoid;
}}
pre code {{
  background: none;
  color: inherit;
  padding: 0;
  font-size: inherit;
}}
table {{
  width: 100%;
  border-collapse: collapse;
  margin: 0 0 {para_gap:.1}px;
}}
thead {{ display: table-header-group; }}
tr {{ break-inside: avoid; }}
th, td {{
  border: 1px solid {table_border};
  padding: 7px 9px;
  text-align: left;
  vertical-align: top;
}}
th {{ font-weight: 700; color: {strong}; }}
hr {{
  border: none;
  border-top: 1px solid {line};
  margin: 18px 0;
}}
img {{
  max-width: 100%;
  height: auto;
  border: 1px solid {line};
  border-radius: 5px;
  padding: 2px;
  break-inside: avoid;
}}
.math-inline svg {{
  display: inline-block;
  vertical-align: middle;
}}
.math-display {{
  text-align: center;
  margin: 10px 0;
  break-inside: avoid;
}}
.math-display svg {{
  display: inline-block;
  max-width: 100%;
  height: auto;
}}
.mermaid-diagram {{
  text-align: center;
  margin: 12px 0;
  break-inside: avoid;
}}
.mermaid-diagram svg {{
  display: inline-block;
  max-width: 100%;
  height: auto;
}}
.task-box {{
  color: {accent};
  font-weight: 600;
  margin-right: 4px;
}}
.footnote {{
  font-size: 0.9em;
  color: {muted};
  margin-bottom: 8px;
}}
.footnote-label {{
  color: {accent};
  margin-right: 6px;
}}
ul, ol {{
  margin: 0 0 {para_gap:.1}px;
  padding-left: 24px;
}}
li {{ margin: 4px 0; }}
</style>{custom_block}
</head>
<body>
<main>
{body}</main>
</body>
</html>
"#,
        title = escape_html(title),
        body_size = theme.body_size,
        line_height = theme.line_height,
        para_gap = theme.paragraph_gap,
        code_size = theme.code_size,
    )
}

fn write_block(out: &mut String, doc_path: &Path, node: &Node, theme: &ResolvedTheme) {
    match node {
        Node::Group(Tag::Heading { level, .. }, children) => {
            let n = heading_number(*level);
            out.push_str(&format!("<h{n}>"));
            write_inlines(out, doc_path, children, theme.text_rgb);
            out.push_str(&format!("</h{n}>"));
        }
        Node::Group(Tag::Paragraph, children) => {
            out.push_str("<p>");
            write_inlines(out, doc_path, children, theme.text_rgb);
            out.push_str("</p>");
        }
        Node::Group(Tag::BlockQuote(_), children) => {
            out.push_str("<blockquote>");
            for child in children {
                write_block(out, doc_path, child, theme);
            }
            out.push_str("</blockquote>");
        }
        Node::Group(Tag::List(start), items) => {
            if let Some(first) = start {
                out.push_str(&format!("<ol start=\"{first}\">"));
                for item in items {
                    write_list_item(out, doc_path, item, theme);
                }
                out.push_str("</ol>");
            } else {
                out.push_str("<ul>");
                for item in items {
                    write_list_item(out, doc_path, item, theme);
                }
                out.push_str("</ul>");
            }
        }
        Node::Group(Tag::Item, children) => {
            out.push_str("<li>");
            for child in children {
                write_block(out, doc_path, child, theme);
            }
            out.push_str("</li>");
        }
        Node::Group(Tag::CodeBlock(kind), children) => {
            let mut text = String::new();
            for child in children {
                child.append_text(&mut text);
            }
            let code = text.trim_end_matches('\n');
            if let CodeBlockKind::Fenced(lang) = kind
                && lang.trim().eq_ignore_ascii_case("mermaid")
                && let Ok((svg, _)) = crate::mermaid::render_mermaid_svg(code, theme)
            {
                out.push_str(&format!("<div class=\"mermaid-diagram\">{svg}</div>"));
                return;
            }
            if let CodeBlockKind::Fenced(lang) = kind
                && !lang.is_empty()
            {
                out.push_str(&format!(
                    "<pre><code class=\"language-{}\">{}</code></pre>",
                    escape_html(lang),
                    escape_html(code)
                ));
            } else {
                out.push_str(&format!("<pre><code>{}</code></pre>", escape_html(code)));
            }
        }
        Node::Group(Tag::Table(alignments), rows) => {
            out.push_str("<table>");
            let mut in_body = false;
            for row in rows {
                match row {
                    Node::Group(Tag::TableHead, cells) => {
                        out.push_str("<thead><tr>");
                        for (idx, cell) in cells.iter().enumerate() {
                            let align = align_attr(alignments.get(idx).copied());
                            out.push_str(&format!("<th{align}>"));
                            if let Node::Group(_, content) = cell {
                                write_inlines(out, doc_path, content, theme.text_rgb);
                            }
                            out.push_str("</th>");
                        }
                        out.push_str("</tr></thead>");
                    }
                    Node::Group(Tag::TableRow, cells) => {
                        if !in_body {
                            out.push_str("<tbody>");
                            in_body = true;
                        }
                        out.push_str("<tr>");
                        for (idx, cell) in cells.iter().enumerate() {
                            let align = align_attr(alignments.get(idx).copied());
                            out.push_str(&format!("<td{align}>"));
                            if let Node::Group(_, content) = cell {
                                write_inlines(out, doc_path, content, theme.text_rgb);
                            }
                            out.push_str("</td>");
                        }
                        out.push_str("</tr>");
                    }
                    _ => {}
                }
            }
            if in_body {
                out.push_str("</tbody>");
            }
            out.push_str("</table>");
        }
        Node::Group(Tag::FootnoteDefinition(label), children) => {
            out.push_str(&format!(
                "<div class=\"footnote\"><span class=\"footnote-label\">[{}]</span>",
                escape_html(label)
            ));
            for child in children {
                write_block(out, doc_path, child, theme);
            }
            out.push_str("</div>");
        }
        Node::Leaf(Event::Rule) => out.push_str("<hr>"),
        Node::Leaf(Event::Html(html)) => write_html_snippet(out, doc_path, html),
        _ => write_inlines(out, doc_path, std::slice::from_ref(node), theme.text_rgb),
    }
}

fn write_list_item(out: &mut String, doc_path: &Path, node: &Node, theme: &ResolvedTheme) {
    if let Node::Group(Tag::Item, children) = node {
        out.push_str("<li>");
        let mut start = 0;
        while start < children.len() {
            let end = children[start..]
                .iter()
                .take_while(|child| {
                    matches!(
                        child,
                        Node::Leaf(_)
                            | Node::Group(
                                Tag::Strong
                                    | Tag::Emphasis
                                    | Tag::Strikethrough
                                    | Tag::Link { .. }
                                    | Tag::Image { .. },
                                _
                            )
                    )
                })
                .count();
            if end > 0 {
                write_inlines(out, doc_path, &children[start..start + end], theme.text_rgb);
                start += end;
            } else {
                write_block(out, doc_path, &children[start], theme);
                start += 1;
            }
        }
        out.push_str("</li>");
    } else {
        write_block(out, doc_path, node, theme);
    }
}

fn write_inlines(out: &mut String, doc_path: &Path, nodes: &[Node], text_rgb: [u8; 3]) {
    for node in nodes {
        match node {
            Node::Group(Tag::Strong, children) => {
                out.push_str("<strong>");
                write_inlines(out, doc_path, children, text_rgb);
                out.push_str("</strong>");
            }
            Node::Group(Tag::Emphasis, children) => {
                out.push_str("<em>");
                write_inlines(out, doc_path, children, text_rgb);
                out.push_str("</em>");
            }
            Node::Group(Tag::Strikethrough, children) => {
                out.push_str("<del>");
                write_inlines(out, doc_path, children, text_rgb);
                out.push_str("</del>");
            }
            Node::Group(Tag::Link { dest_url, title, .. }, children) => {
                let title_attr = if title.is_empty() {
                    String::new()
                } else {
                    format!(" title=\"{}\"", escape_html(title))
                };
                out.push_str(&format!("<a href=\"{}\"{title_attr}>", escape_html(dest_url)));
                write_inlines(out, doc_path, children, text_rgb);
                out.push_str("</a>");
            }
            Node::Group(Tag::Image { dest_url, .. }, children) => {
                let mut alt = String::new();
                for child in children {
                    child.append_text(&mut alt);
                }
                write_image(out, doc_path, dest_url, &alt);
            }
            Node::Group(_, children) => {
                write_inlines(out, doc_path, children, text_rgb);
            }
            Node::Leaf(Event::Text(text)) => out.push_str(&escape_html(text)),
            Node::Leaf(Event::Code(text)) => {
                out.push_str("<code>");
                out.push_str(&escape_html(text));
                out.push_str("</code>");
            }
            Node::Leaf(Event::InlineMath(tex)) => {
                if let Some((svg, (width_em, height_em))) =
                    math::render_svg_colored(tex, false, text_rgb)
                {
                    let styled = inject_svg_style(&svg, width_em, height_em);
                    out.push_str(&format!("<span class=\"math-inline\">{styled}</span>"));
                } else {
                    out.push_str(&format!("<code>${}$</code>", escape_html(tex)));
                }
            }
            Node::Leaf(Event::DisplayMath(tex)) => {
                if let Some((svg, (width_em, height_em))) =
                    math::render_svg_colored(tex, true, text_rgb)
                {
                    let styled = inject_svg_style(&svg, width_em, height_em);
                    out.push_str(&format!("<div class=\"math-display\">{styled}</div>"));
                } else {
                    out.push_str(&format!("<pre><code>$${}$$</code></pre>", escape_html(tex)));
                }
            }
            Node::Leaf(Event::InlineHtml(html) | Event::Html(html)) => {
                write_html_snippet(out, doc_path, html);
            }
            Node::Leaf(Event::SoftBreak) => out.push('\n'),
            Node::Leaf(Event::HardBreak) => out.push_str("<br>"),
            Node::Leaf(Event::TaskListMarker(done)) => {
                out.push_str(if *done {
                    "<span class=\"task-box\">☑</span>"
                } else {
                    "<span class=\"task-box\">☐</span>"
                });
            }
            Node::Leaf(Event::FootnoteReference(label)) => {
                out.push_str(&format!(
                    "<sup><span class=\"footnote-label\">[{}]</span></sup>",
                    escape_html(label)
                ));
            }
            _ => {}
        }
    }
}

fn write_html_snippet(out: &mut String, doc_path: &Path, html: &str) {
    if let Some(caps) = HTML_IMAGE.captures(html) {
        let src = caps.get(1).or_else(|| caps.get(2)).unwrap().as_str();
        write_image(out, doc_path, src, "");
    } else {
        out.push_str(&format!("<code>{}</code>", escape_html(html)));
    }
}

fn write_image(out: &mut String, doc_path: &Path, dest: &str, alt: &str) {
    if let Some(picture) = Picture::new(doc_path, dest, alt)
        && let Ok(bytes) = fs::read(&picture.path)
    {
        let mime = mime_for_path(&picture.path);
        let encoded = encode_base64(&bytes);
        out.push_str(&format!(
            "<img src=\"data:{mime};base64,{encoded}\" alt=\"{}\">",
            escape_html(alt)
        ));
    } else if dest.starts_with("https://") || dest.starts_with("http://") {
        out.push_str(&format!(
            "<img src=\"{}\" alt=\"{}\">",
            escape_html(dest),
            escape_html(alt)
        ));
    } else {
        out.push_str(&escape_html(&format!("[图片：{alt}]")));
    }
}

fn inject_svg_style(svg: &str, width_em: f32, height_em: f32) -> String {
    let style =
        format!("style=\"width:{width_em:.3}em;height:{height_em:.3}em;vertical-align:middle;\"");
    if let Some(pos) = svg.find("<svg") {
        let insert_at = pos + 4;
        format!("{} {style}{}", &svg[..insert_at], &svg[insert_at..])
    } else {
        svg.to_owned()
    }
}

fn heading_number(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

fn align_attr(alignment: Option<Alignment>) -> &'static str {
    match alignment {
        Some(Alignment::Left) => " style=\"text-align:left\"",
        Some(Alignment::Center) => " style=\"text-align:center\"",
        Some(Alignment::Right) => " style=\"text-align:right\"",
        _ => "",
    }
}

fn mime_for_path(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("svg") => "image/svg+xml",
        Some("bmp") => "image/bmp",
        Some("ico") => "image/x-icon",
        Some("apng") => "image/apng",
        _ => "application/octet-stream",
    }
}

fn quote_css_font(name: &str) -> String {
    let escaped = name.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

pub fn pdf_body_font_stack(theme: &ResolvedTheme) -> String {
    let mut parts = Vec::new();
    if let Some(latin) = &theme.latin_font {
        parts.push(quote_css_font(latin));
    }
    if let Some(cjk) = &theme.cjk_font {
        parts.push(quote_css_font(cjk));
    }
    parts.extend([
        "-apple-system".to_owned(),
        "BlinkMacSystemFont".to_owned(),
        "\"Segoe UI\"".to_owned(),
        "\"PingFang SC\"".to_owned(),
        "\"Microsoft YaHei\"".to_owned(),
        "\"Noto Sans SC\"".to_owned(),
        "sans-serif".to_owned(),
    ]);
    parts.join(", ")
}

pub fn pdf_mono_font_stack(theme: &ResolvedTheme) -> String {
    let mut parts = Vec::new();
    if let Some(mono) = &theme.mono_font_choice {
        parts.push(quote_css_font(mono));
    }
    if let Some(cjk) = &theme.cjk_font {
        parts.push(quote_css_font(cjk));
    }
    parts.extend([
        "\"SF Mono\"".to_owned(),
        "Menlo".to_owned(),
        "Consolas".to_owned(),
        "\"Cascadia Code\"".to_owned(),
        "\"Courier New\"".to_owned(),
        "\"PingFang SC\"".to_owned(),
        "\"Microsoft YaHei\"".to_owned(),
        "monospace".to_owned(),
    ]);
    parts.join(", ")
}

fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    let mut i = 0;
    while i < input.len() {
        let b0 = input[i];
        let b1 = if i + 1 < input.len() { input[i + 1] } else { 0 };
        let b2 = if i + 2 < input.len() { input[i + 2] } else { 0 };
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if i + 1 < input.len() {
            out.push(TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if i + 2 < input.len() {
            out.push(TABLE[(b2 & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        i += 3;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document;

    #[test]
    fn builds_self_contained_html_with_math_images_tables_and_custom_css() -> std::io::Result<()> {
        let temp = tempfile::tempdir()?;
        let img = temp.path().join("示例图.svg");
        fs::write(
            &img,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="40"><rect width="80" height="40" fill="blue"/></svg>"#,
        )?;
        let md_path = temp.path().join("笔记.md");
        let md = "# 中文标题\n\n含 <tag> & $a+b$：\n\n$$E = mc^2$$\n\n![图表](%E7%A4%BA%E4%BE%8B%E5%9B%BE.svg)\n\n| 列1 | 列2 |\n| --- | ---: |\n| 值1 | 2 |\n\n```mermaid\nflowchart LR\n  A[开始] --> B[结束]\n```\n";
        fs::write(&md_path, md)?;
        let sections = document::parse(md);
        let theme = ResolvedTheme::default();
        let html = build_html(
            &md_path,
            "笔记",
            &sections,
            Some("h1 { color: #0550ae; } </style><script>bad()</script>"),
            Some(800.0),
            &theme,
        );
        assert!(html.contains("<h1>中文标题</h1>"));
        assert!(html.contains("<code>&lt;tag&gt;</code> &amp;"));
        assert!(html.contains("class=\"math-inline\""));
        assert!(html.contains("class=\"math-display\""));
        assert!(html.contains("<div class=\"mermaid-diagram\"><svg"));
        assert!(html.contains("开始"));
        assert!(html.contains("<svg"));
        assert!(html.contains("data:image/svg+xml;base64,"));
        assert!(html.contains("text-align:right"));
        assert!(html.contains("id=\"custom-css\""));
        assert!(html.contains(r"<\/style"));
        assert!(!html.contains("</style><script>"));
        Ok(())
    }

    #[test]
    fn exports_valid_pdf_to_chinese_path_when_browser_is_available() -> std::io::Result<()> {
        if find_browser().is_none() {
            return Ok(());
        }
        let temp = tempfile::tempdir()?;
        let md_path = temp.path().join("测试文档.md");
        let md = "# 导出 PDF 测试\n\n正文包含中文、行内公式 $\\alpha + \\beta$ 和块级公式：\n\n$$\\frac{\\Delta n}{n} = 10^{-4}$$\n\n| 指标 | 数值 |\n| --- | --- |\n| 波长 | 400 nm |\n";
        fs::write(&md_path, md)?;
        let sections = document::parse(md);
        let out_pdf = temp.path().join("导出测试.pdf");
        let theme = ResolvedTheme::default();
        let saved = export_pdf(
            &out_pdf,
            &md_path,
            "测试文档",
            &sections,
            Some("h1 { color: #2f52a1; }"),
            Some(760.0),
            &theme,
        )
        .expect("export pdf with installed browser");
        assert_eq!(saved, out_pdf);
        let bytes = fs::read(&out_pdf)?;
        assert!(bytes.starts_with(b"%PDF-"), "missing PDF header");
        assert!(bytes.len() > 4096, "pdf unexpectedly small: {}", bytes.len());
        Ok(())
    }

    #[test]
    fn injects_user_font_stacks_in_priority_order() {
        let theme = crate::theme::ThemeConfig {
            latin_font: "Inter".to_owned(),
            cjk_font: "Noto Sans SC".to_owned(),
            mono_font: "JetBrains Mono".to_owned(),
            ..Default::default()
        }
        .resolve();
        let body_stack = pdf_body_font_stack(&theme);
        assert!(
            body_stack.starts_with("\"Inter\", \"Noto Sans SC\", "),
            "unexpected body stack: {body_stack}"
        );
        let mono_stack = pdf_mono_font_stack(&theme);
        assert!(
            mono_stack.starts_with("\"JetBrains Mono\", \"Noto Sans SC\", "),
            "unexpected mono stack: {mono_stack}"
        );
    }
}
