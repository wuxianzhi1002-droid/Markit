use gpui::{Font, FontFallbacks, FontFeatures, FontStyle, FontWeight, Hsla, SharedString, rgb, rgba};
use serde::{Deserialize, Serialize};

pub const DEFAULT_BODY_SIZE: f32 = 16.0;
pub const MIN_BODY_SIZE: f32 = 12.0;
pub const MAX_BODY_SIZE: f32 = 24.0;
pub const DEFAULT_LINE_HEIGHT: f32 = 1.65;
pub const MIN_LINE_HEIGHT: f32 = 1.30;
pub const MAX_LINE_HEIGHT: f32 = 2.20;
pub const DEFAULT_PARAGRAPH_GAP: f32 = 14.0;
pub const MIN_PARAGRAPH_GAP: f32 = 6.0;
pub const MAX_PARAGRAPH_GAP: f32 = 28.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreset {
    #[default]
    DefaultLight,
    SoftLight,
    WarmPaper,
    Dark,
}

impl ThemePreset {
    pub const ALL: [Self; 4] = [
        Self::DefaultLight,
        Self::SoftLight,
        Self::WarmPaper,
        Self::Dark,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::DefaultLight => "默认浅色",
            Self::SoftLight => "柔和浅色",
            Self::WarmPaper => "暖纸阅读",
            Self::Dark => "深色夜间",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeConfig {
    pub preset: ThemePreset,
    pub body_size: f32,
    pub line_height: f32,
    pub paragraph_gap: f32,
    pub code_size: f32,
    pub cjk_font: String,
    pub latin_font: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub body_font: String,
    pub mono_font: String,
    pub paper_bg: Option<String>,
    pub text_color: Option<String>,
    pub accent_color: Option<String>,
    pub table_border: Option<String>,
    pub quote_bg: Option<String>,
    pub code_bg: Option<String>,
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            preset: ThemePreset::DefaultLight,
            body_size: DEFAULT_BODY_SIZE,
            line_height: DEFAULT_LINE_HEIGHT,
            paragraph_gap: DEFAULT_PARAGRAPH_GAP,
            code_size: DEFAULT_BODY_SIZE,
            cjk_font: String::new(),
            latin_font: String::new(),
            body_font: String::new(),
            mono_font: String::new(),
            paper_bg: None,
            text_color: None,
            accent_color: None,
            table_border: None,
            quote_bg: None,
            code_bg: None,
        }
    }
}

impl ThemeConfig {
    pub fn clamp(&mut self) {
        self.body_size = clamp_finite(
            self.body_size,
            DEFAULT_BODY_SIZE,
            MIN_BODY_SIZE,
            MAX_BODY_SIZE,
        );
        self.line_height = clamp_finite(
            self.line_height,
            DEFAULT_LINE_HEIGHT,
            MIN_LINE_HEIGHT,
            MAX_LINE_HEIGHT,
        );
        self.paragraph_gap = clamp_finite(
            self.paragraph_gap,
            DEFAULT_PARAGRAPH_GAP,
            MIN_PARAGRAPH_GAP,
            MAX_PARAGRAPH_GAP,
        );
        // Code size is unified with body size.
        self.code_size = self.body_size;
    }

    pub fn reset_colors(&mut self) {
        self.paper_bg = None;
        self.text_color = None;
        self.accent_color = None;
        self.table_border = None;
        self.quote_bg = None;
        self.code_bg = None;
    }

    pub fn resolve(&self) -> ResolvedTheme {
        let mut cfg = self.clone();
        cfg.clamp();

        let (
            is_dark,
            window_rgb,
            titlebar_rgb,
            titlebar_border_rgb,
            panel_border_rgb,
            hover_rgb,
            active_rgb,
            button_rgb,
            button_border_rgb,
            modal_rgb,
            modal_backdrop_hex,
            selection_hex,
            search_match_rgb,
            danger_rgb,
            mut paper_rgb,
            mut text_rgb,
            strong_rgb,
            muted_rgb,
            mut accent_rgb,
            line_rgb,
            mut table_border_rgb,
            mut code_bg_rgb,
            code_text_rgb,
            mut quote_bg_rgb,
            quote_border_rgb,
        ) = match cfg.preset {
            ThemePreset::DefaultLight => (
                false,
                0xf6f8fb,
                0xf0f4fa,
                0xdce5f2,
                0xdce5f2,
                0xe8f0fd,
                0xdbe7fb,
                0xf8fafe,
                0xd6e1f3,
                0xffffff,
                0x2c3e6452,
                0xdae5fcff,
                0xffeaaa,
                0xa73546,
                0xffffff,
                0x24292f,
                0x1a1e24,
                0x566681,
                0x2f52a1,
                0xd6e1f3,
                0xdadce0,
                0xedf3fc,
                0x2f52a1,
                0xedf3fc,
                0xa8bcdc,
            ),
            ThemePreset::SoftLight => (
                false,
                0xf2f4f7,
                0xebeff4,
                0xd8dee6,
                0xd8dee6,
                0xe5ebf3,
                0xd9e3f1,
                0xf7f9fc,
                0xd3dbe6,
                0xfcfcfd,
                0x2c3e6448,
                0xd5e3fbff,
                0xfce8b2,
                0xa73546,
                0xf9fafb,
                0x2c333c,
                0x1c2128,
                0x5f6b7a,
                0x355c9a,
                0xdbe2ea,
                0xd5dbe3,
                0xedf1f6,
                0x2d508f,
                0xedf1f6,
                0x9fb3cc,
            ),
            ThemePreset::WarmPaper => (
                false,
                0xf4efe4,
                0xede6d8,
                0xdcd2be,
                0xdcd2be,
                0xe9e1cf,
                0xded3bb,
                0xf8f3e8,
                0xd6cbb5,
                0xfdf9f2,
                0x3c322452,
                0xf1dfbcff,
                0xf5db9b,
                0xa33a3a,
                0xfbf7ee,
                0x3b3228,
                0x241d15,
                0x746756,
                0x8a5126,
                0xdfd5c1,
                0xd8ceba,
                0xf1ebdc,
                0x7c451c,
                0xf2ebdc,
                0xc8b496,
            ),
            ThemePreset::Dark => (
                true,
                0x151921,
                0x1a1f29,
                0x2a3140,
                0x2a3140,
                0x283142,
                0x314059,
                0x242b38,
                0x364053,
                0x1f2530,
                0x00000088,
                0x264f78aa,
                0x6e5520,
                0xf87171,
                0x1d222c,
                0xdce3ec,
                0xf3f6fa,
                0x8f9cb0,
                0x72a1f5,
                0x30394a,
                0x384152,
                0x262d3a,
                0x9ec1ff,
                0x232a36,
                0x4c6896,
            ),
        };

        if let Some(c) = cfg.paper_bg.as_deref().and_then(parse_hex_rgb) {
            paper_rgb = c;
        }
        if let Some(c) = cfg.text_color.as_deref().and_then(parse_hex_rgb) {
            text_rgb = c;
        }
        if let Some(c) = cfg.accent_color.as_deref().and_then(parse_hex_rgb) {
            accent_rgb = c;
        }
        if let Some(c) = cfg.table_border.as_deref().and_then(parse_hex_rgb) {
            table_border_rgb = c;
        }
        if let Some(c) = cfg.quote_bg.as_deref().and_then(parse_hex_rgb) {
            quote_bg_rgb = c;
        }
        if let Some(c) = cfg.code_bg.as_deref().and_then(parse_hex_rgb) {
            code_bg_rgb = c;
        }

        let latin_trimmed = cfg.latin_font.trim();
        let cjk_trimmed = if !cfg.cjk_font.trim().is_empty() {
            cfg.cjk_font.trim()
        } else if latin_trimmed.is_empty() && !cfg.body_font.trim().is_empty() {
            cfg.body_font.trim()
        } else {
            ""
        };
        let mono_trimmed = cfg.mono_font.trim();

        let (body_font, body_fallbacks) = match (latin_trimmed.is_empty(), cjk_trimmed.is_empty()) {
            (false, false) => (
                SharedString::from(latin_trimmed.to_owned()),
                Some(FontFallbacks::from_fonts(vec![cjk_trimmed.to_owned()])),
            ),
            (true, false) => (SharedString::from(cjk_trimmed.to_owned()), None),
            (false, true) => (SharedString::from(latin_trimmed.to_owned()), None),
            (true, true) => (default_body_font(), None),
        };
        let mono_font = if mono_trimmed.is_empty() {
            default_mono_font()
        } else {
            SharedString::from(mono_trimmed.to_owned())
        };
        let mono_fallbacks = (!cjk_trimmed.is_empty())
            .then(|| FontFallbacks::from_fonts(vec![cjk_trimmed.to_owned()]));
        let cjk_font = (!cjk_trimmed.is_empty()).then(|| SharedString::from(cjk_trimmed.to_owned()));
        let latin_font =
            (!latin_trimmed.is_empty()).then(|| SharedString::from(latin_trimmed.to_owned()));
        let mono_font_choice =
            (!mono_trimmed.is_empty()).then(|| SharedString::from(mono_trimmed.to_owned()));

        ResolvedTheme {
            is_dark,
            window_bg: rgb(window_rgb).into(),
            titlebar_bg: rgb(titlebar_rgb).into(),
            titlebar_border: rgb(titlebar_border_rgb).into(),
            panel_border: rgb(panel_border_rgb).into(),
            hover_bg: rgb(hover_rgb).into(),
            active_bg: rgb(active_rgb).into(),
            button_bg: rgb(button_rgb).into(),
            button_border: rgb(button_border_rgb).into(),
            modal_bg: rgb(modal_rgb).into(),
            modal_backdrop: rgba(modal_backdrop_hex).into(),
            selection_bg: rgba(selection_hex).into(),
            search_match_bg: rgb(search_match_rgb).into(),
            danger: rgb(danger_rgb).into(),
            paper_bg: rgb(paper_rgb).into(),
            paper_rgb: u32_to_rgb(paper_rgb),
            text: rgb(text_rgb).into(),
            text_rgb: u32_to_rgb(text_rgb),
            strong: rgb(strong_rgb).into(),
            strong_rgb: u32_to_rgb(strong_rgb),
            muted: rgb(muted_rgb).into(),
            muted_rgb: u32_to_rgb(muted_rgb),
            accent: rgb(accent_rgb).into(),
            accent_rgb: u32_to_rgb(accent_rgb),
            line: rgb(line_rgb).into(),
            line_rgb: u32_to_rgb(line_rgb),
            table_border: rgb(table_border_rgb).into(),
            table_border_rgb: u32_to_rgb(table_border_rgb),
            code_bg: rgb(code_bg_rgb).into(),
            code_bg_rgb: u32_to_rgb(code_bg_rgb),
            code_text: rgb(code_text_rgb).into(),
            code_text_rgb: u32_to_rgb(code_text_rgb),
            quote_bg: rgb(quote_bg_rgb).into(),
            quote_bg_rgb: u32_to_rgb(quote_bg_rgb),
            quote_border: rgb(quote_border_rgb).into(),
            quote_border_rgb: u32_to_rgb(quote_border_rgb),
            body_font,
            body_fallbacks,
            mono_font,
            mono_fallbacks,
            cjk_font,
            latin_font,
            mono_font_choice,
            body_size: cfg.body_size,
            line_height: cfg.line_height,
            paragraph_gap: cfg.paragraph_gap,
            code_size: cfg.body_size,
            syntax: SyntaxPalette::for_mode(is_dark),
        }
    }
}

#[derive(Clone, Debug)]
pub struct SyntaxPalette {
    pub is_dark: bool,
    pub text: Hsla,
    pub marker: Hsla,
    pub heading: Hsla,
    pub heading_marker: Hsla,
    pub bold: Hsla,
    pub italic: Hsla,
    pub code_text: Hsla,
    pub code_bg: Hsla,
    pub red: Hsla,
    pub math_text: Hsla,
    pub math_bg: Hsla,
    pub link: Hsla,
    pub link_url: Hsla,
    pub quote: Hsla,
}

impl SyntaxPalette {
    pub fn for_mode(is_dark: bool) -> Self {
        if is_dark {
            // GitHub Dark Default inspired
            Self {
                is_dark: true,
                text: rgb(0xdce3ec).into(),
                marker: rgb(0x8b949e).into(),
                heading: rgb(0x79c0ff).into(),
                heading_marker: rgb(0x58a6ff).into(),
                bold: rgb(0xffa657).into(),
                italic: rgb(0xd2a8ff).into(),
                code_text: rgb(0x7ee787).into(),
                code_bg: rgb(0x253042).into(),
                red: rgb(0xff7b72).into(),
                math_text: rgb(0x76e3ea).into(),
                math_bg: rgb(0x1e3038).into(),
                link: rgb(0x79c0ff).into(),
                link_url: rgb(0xa5d6ff).into(),
                quote: rgb(0x9aa6b8).into(),
            }
        } else {
            // GitHub Light Default inspired
            Self {
                is_dark: false,
                text: rgb(0x24292f).into(),
                marker: rgb(0x6e7781).into(),
                heading: rgb(0x0550ae).into(),
                heading_marker: rgb(0x4a7cc7).into(),
                bold: rgb(0x953800).into(),
                italic: rgb(0x8250df).into(),
                code_text: rgb(0x116329).into(),
                code_bg: rgb(0xeef3f8).into(),
                red: rgb(0xcf222e).into(),
                math_text: rgb(0x0e7490).into(),
                math_bg: rgb(0xeff8fa).into(),
                link: rgb(0x0969da).into(),
                link_url: rgb(0x0a3069).into(),
                quote: rgb(0x57606a).into(),
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct ResolvedTheme {
    #[cfg_attr(not(test), allow(dead_code))]
    pub is_dark: bool,
    pub window_bg: Hsla,
    pub titlebar_bg: Hsla,
    pub titlebar_border: Hsla,
    pub panel_border: Hsla,
    pub hover_bg: Hsla,
    pub active_bg: Hsla,
    pub button_bg: Hsla,
    pub button_border: Hsla,
    pub modal_bg: Hsla,
    pub modal_backdrop: Hsla,
    pub selection_bg: Hsla,
    pub search_match_bg: Hsla,
    pub danger: Hsla,
    pub paper_bg: Hsla,
    pub paper_rgb: [u8; 3],
    pub text: Hsla,
    pub text_rgb: [u8; 3],
    pub strong: Hsla,
    pub strong_rgb: [u8; 3],
    pub muted: Hsla,
    pub muted_rgb: [u8; 3],
    pub accent: Hsla,
    pub accent_rgb: [u8; 3],
    pub line: Hsla,
    pub line_rgb: [u8; 3],
    pub table_border: Hsla,
    pub table_border_rgb: [u8; 3],
    pub code_bg: Hsla,
    pub code_bg_rgb: [u8; 3],
    pub code_text: Hsla,
    pub code_text_rgb: [u8; 3],
    pub quote_bg: Hsla,
    pub quote_bg_rgb: [u8; 3],
    pub quote_border: Hsla,
    pub quote_border_rgb: [u8; 3],
    pub body_font: SharedString,
    pub body_fallbacks: Option<FontFallbacks>,
    pub mono_font: SharedString,
    pub mono_fallbacks: Option<FontFallbacks>,
    pub cjk_font: Option<SharedString>,
    pub latin_font: Option<SharedString>,
    pub mono_font_choice: Option<SharedString>,
    pub body_size: f32,
    pub line_height: f32,
    pub paragraph_gap: f32,
    pub code_size: f32,
    pub syntax: SyntaxPalette,
}

impl ResolvedTheme {
    pub fn body_font_spec(&self, weight: FontWeight, style: FontStyle) -> Font {
        Font {
            family: self.body_font.clone(),
            features: FontFeatures::default(),
            fallbacks: self.body_fallbacks.clone(),
            weight,
            style,
        }
    }

    pub fn mono_font_spec(&self, weight: FontWeight, style: FontStyle) -> Font {
        Font {
            family: self.mono_font.clone(),
            features: FontFeatures::default(),
            fallbacks: self.mono_fallbacks.clone(),
            weight,
            style,
        }
    }
}

impl Default for ResolvedTheme {
    fn default() -> Self {
        ThemeConfig::default().resolve()
    }
}

pub fn rgb_hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn u32_to_rgb(value: u32) -> [u8; 3] {
    [
        ((value >> 16) & 0xff) as u8,
        ((value >> 8) & 0xff) as u8,
        (value & 0xff) as u8,
    ]
}

fn clamp_finite(value: f32, fallback: f32, min: f32, max: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

pub fn parse_hex_rgb(input: &str) -> Option<u32> {
    let hex = input.trim().strip_prefix('#')?;
    match hex.len() {
        3 => {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()?;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()?;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()?;
            let r = (r << 4) | r;
            let g = (g << 4) | g;
            let b = (b << 4) | b;
            Some(((r as u32) << 16) | ((g as u32) << 8) | b as u32)
        }
        6 => u32::from_str_radix(hex, 16).ok(),
        _ => None,
    }
}

fn default_body_font() -> SharedString {
    if cfg!(target_os = "windows") {
        SharedString::from("Segoe UI")
    } else if cfg!(target_os = "macos") {
        SharedString::from(".AppleSystemUIFont")
    } else {
        SharedString::from(".SystemUIFont")
    }
}

fn default_mono_font() -> SharedString {
    if cfg!(target_os = "windows") {
        SharedString::from("Consolas")
    } else if cfg!(target_os = "macos") {
        SharedString::from("Menlo")
    } else {
        SharedString::from("monospace")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_colors_and_clamps_typography() {
        assert_eq!(parse_hex_rgb("#fff"), Some(0xffffff));
        assert_eq!(parse_hex_rgb("#0550ae"), Some(0x0550ae));
        assert_eq!(parse_hex_rgb("0550ae"), None);
        assert_eq!(parse_hex_rgb("#12345"), None);

        let mut cfg = ThemeConfig {
            preset: ThemePreset::Dark,
            body_size: 99.0,
            line_height: 0.2,
            paragraph_gap: f32::NAN,
            code_size: 4.0,
            paper_bg: Some("#112233".to_owned()),
            ..Default::default()
        };
        cfg.clamp();
        let resolved = cfg.resolve();
        assert!(resolved.is_dark);
        assert_eq!(resolved.body_size, MAX_BODY_SIZE);
        assert_eq!(resolved.line_height, MIN_LINE_HEIGHT);
        assert_eq!(resolved.paragraph_gap, DEFAULT_PARAGRAPH_GAP);
        assert_eq!(resolved.code_size, resolved.body_size);
        assert_eq!(resolved.paper_rgb, [0x11, 0x22, 0x33]);
    }

    #[test]
    fn theme_config_roundtrips_and_resolves_font_fallbacks() {
        let cfg = ThemeConfig {
            preset: ThemePreset::WarmPaper,
            body_size: 17.5,
            line_height: 1.75,
            paragraph_gap: 16.0,
            cjk_font: "Microsoft YaHei UI".to_owned(),
            latin_font: "Segoe UI".to_owned(),
            mono_font: "Cascadia Mono".to_owned(),
            accent_color: Some("#2f52a1".to_owned()),
            ..Default::default()
        };
        let json = serde_json::to_string(&cfg).unwrap();
        let back: ThemeConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(cfg, back);

        // Both latin and cjk set -> latin primary, cjk fallback; mono inherits cjk fallback.
        let both = back.resolve();
        assert_eq!(both.body_font.as_ref(), "Segoe UI");
        assert_eq!(
            both.body_fallbacks.as_ref().map(|f| f.fallback_list()),
            Some(&["Microsoft YaHei UI".to_owned()][..])
        );
        assert_eq!(both.mono_font.as_ref(), "Cascadia Mono");
        assert_eq!(
            both.mono_fallbacks.as_ref().map(|f| f.fallback_list()),
            Some(&["Microsoft YaHei UI".to_owned()][..])
        );
        assert_eq!(both.code_size, both.body_size);

        // Only cjk set -> cjk primary, no fallback.
        let cjk_only = ThemeConfig {
            cjk_font: "SimSun".to_owned(),
            ..Default::default()
        }
        .resolve();
        assert_eq!(cjk_only.body_font.as_ref(), "SimSun");
        assert!(cjk_only.body_fallbacks.is_none());

        // Only latin set -> latin primary, no fallback.
        let latin_only = ThemeConfig {
            latin_font: "Georgia".to_owned(),
            ..Default::default()
        }
        .resolve();
        assert_eq!(latin_only.body_font.as_ref(), "Georgia");
        assert!(latin_only.body_fallbacks.is_none());
        assert!(latin_only.mono_fallbacks.is_none());

        // Legacy body_font migrates into cjk when new fields are empty.
        let legacy: ThemeConfig = serde_json::from_str(r#"{"body_font":"KaiTi","code_size":11}"#).unwrap();
        let resolved_legacy = legacy.resolve();
        assert_eq!(resolved_legacy.body_font.as_ref(), "KaiTi");
        assert_eq!(resolved_legacy.cjk_font.as_deref(), Some("KaiTi"));
        assert_eq!(resolved_legacy.code_size, resolved_legacy.body_size);
    }
}
