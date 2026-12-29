use crate::{
    media::parse_svg_size,
    theme::{ResolvedTheme, rgb_hex},
};
use gpui::{Image, ImageFormat};
use mermaid_rs_renderer::{RenderOptions, Theme as MermaidTheme, render_with_options};
use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
};

const MAX_CACHE_ENTRIES: usize = 128;

#[derive(Clone)]
pub struct MermaidDiagram {
    pub image: Arc<Image>,
    pub svg_bytes: Arc<[u8]>,
    #[allow(dead_code)]
    pub svg_text: String,
    pub natural_size: (f32, f32),
}

#[derive(Default)]
pub struct MermaidCache {
    entries: HashMap<(u64, bool, [u8; 3]), Result<MermaidDiagram, String>>,
}

impl MermaidCache {
    pub fn get_or_render(
        &mut self,
        source: &str,
        theme: &ResolvedTheme,
    ) -> Result<MermaidDiagram, String> {
        let key = (hash_source(source), theme.is_dark, theme.paper_rgb);
        if let Some(cached) = self.entries.get(&key) {
            return cached.clone();
        }
        if self.entries.len() >= MAX_CACHE_ENTRIES {
            self.entries.clear();
        }
        let result = render_mermaid_svg(source, theme).map(|(svg_text, natural_size)| {
            let bytes = svg_text.as_bytes().to_vec();
            let image = Arc::new(Image::from_bytes(ImageFormat::Svg, bytes.clone()));
            let svg_bytes: Arc<[u8]> = Arc::from(bytes);
            MermaidDiagram {
                image,
                svg_bytes,
                svg_text,
                natural_size,
            }
        });
        self.entries.insert(key, result.clone());
        result
    }
}

pub fn hash_source(source: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    source.hash(&mut hasher);
    hasher.finish()
}

pub fn render_mermaid_svg(
    source: &str,
    theme: &ResolvedTheme,
) -> Result<(String, (f32, f32)), String> {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return Err("图表内容为空".to_owned());
    }

    let mut mermaid_theme = if theme.is_dark {
        let mut t = MermaidTheme::dark();
        t.background = rgb_hex(theme.paper_rgb);
        t.primary_color = "#262d3a".to_owned();
        t.primary_border_color = "#4c6896".to_owned();
        t.primary_text_color = "#dce3ec".to_owned();
        t.text_color = "#dce3ec".to_owned();
        t.line_color = "#8f9cb0".to_owned();
        t.edge_label_background = rgb_hex(theme.paper_rgb);
        t.cluster_background = "#232a36".to_owned();
        t.cluster_border = "#384152".to_owned();
        t.sequence_actor_fill = "#262d3a".to_owned();
        t.sequence_actor_border = "#4c6896".to_owned();
        t
    } else {
        let mut t = MermaidTheme::modern();
        t.background = rgb_hex(theme.paper_rgb);
        t
    };

    mermaid_theme.font_family =
        r#""Segoe UI", "Microsoft YaHei", "PingFang SC", "Noto Sans SC", "DejaVu Sans", sans-serif"#
            .to_owned();

    let options = RenderOptions {
        theme: mermaid_theme,
        ..RenderOptions::default()
    };

    let svg = render_with_options(trimmed, options).map_err(|err| err.to_string())?;
    let dims = parse_svg_size(&svg).unwrap_or((640.0, 360.0));
    Ok((svg, (dims.0.max(1.0), dims.1.max(1.0))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{ThemeConfig, ThemePreset};

    #[test]
    fn renders_chinese_flowchart_in_light_and_dark_themes() {
        let diagram = "flowchart LR\n  A[开始] --> B{判断}\n  B -->|是| C[完成]\n  B -->|否| D[重试]\n";
        for preset in [ThemePreset::DefaultLight, ThemePreset::Dark] {
            let theme = ThemeConfig {
                preset,
                ..Default::default()
            }
            .resolve();
            let (svg, (w, h)) = render_mermaid_svg(diagram, &theme).expect("render flowchart");
            assert!(svg.contains("<svg"), "missing svg tag for {preset:?}");
            assert!(svg.contains("开始"), "missing CJK label for {preset:?}");
            assert!(svg.contains("完成"), "missing CJK label for {preset:?}");
            assert!(!svg.contains("<foreignObject"), "unexpected foreignObject");
            assert!(w > 0.0 && h > 0.0, "invalid dimensions: {w}x{h}");
        }
    }

    #[test]
    fn renders_sequence_diagram_and_handles_invalid_input() {
        let theme = ResolvedTheme::default();
        let seq = "sequenceDiagram\n  Alice->>Bob: 你好\n  Bob-->>Alice: 收到\n";
        let (svg, (w, h)) = render_mermaid_svg(seq, &theme).expect("render sequence");
        assert!(svg.contains("<svg"));
        assert!(svg.contains("你好"));
        assert!(w > 0.0 && h > 0.0);

        assert!(render_mermaid_svg("", &theme).is_err());
        let mut cache = MermaidCache::default();
        let first = cache.get_or_render(seq, &theme).expect("cache render");
        let second = cache.get_or_render(seq, &theme).expect("cache hit");
        assert!(Arc::ptr_eq(&first.image, &second.image));
    }
}
