#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    macos_check::run();
}

#[cfg(target_os = "macos")]
mod macos_check {
    use gpui::{
        Font, FontFallbacks, FontFeatures, FontRun, FontStyle, FontWeight, Platform,
        PlatformTextSystem, RenderGlyphParams, point, px,
    };
    use std::sync::Arc;

    fn make_font(family: &str, fallbacks: Option<FontFallbacks>) -> Font {
        Font {
            family: family.to_owned().into(),
            features: FontFeatures::default(),
            fallbacks,
            weight: FontWeight::NORMAL,
            style: FontStyle::Normal,
        }
    }

    fn verify_font_renders_ascii_and_cjk(
        ts: &Arc<dyn PlatformTextSystem>,
        label: &str,
        font: Font,
    ) {
        let text = "Markit 中文测试";
        let font_size = px(16.0);
        let font_id = ts
            .font_id(&font)
            .unwrap_or_else(|err| panic!("{label}: failed to resolve font {font:?}: {err}"));
        let layout = ts.layout_line(
            text,
            font_size,
            &[FontRun {
                font_id,
                len: text.len(),
            }],
        );
        assert!(
            !layout.runs.is_empty(),
            "{label}: layout produced no glyph runs for {text:?}"
        );

        let targets = [('M', 0usize), ('中', text.find('中').expect("index of 中"))];
        for (ch, target_ix) in targets {
            let mut found = None;
            for run in &layout.runs {
                for glyph in &run.glyphs {
                    if glyph.index == target_ix {
                        found = Some((run.font_id, glyph));
                        break;
                    }
                }
                if found.is_some() {
                    break;
                }
            }
            let (run_font_id, glyph) = found.unwrap_or_else(|| {
                panic!("{label}: missing shaped glyph for '{ch}' at byte {target_ix}")
            });
            let params = RenderGlyphParams {
                font_id: run_font_id,
                glyph_id: glyph.id,
                font_size,
                subpixel_variant: point(0u8, 0u8),
                scale_factor: 2.0,
                is_emoji: glyph.is_emoji,
                subpixel_rendering: false,
                dilation: 0,
            };
            let bounds = ts
                .glyph_raster_bounds(&params)
                .unwrap_or_else(|err| panic!("{label}: raster bounds failed for '{ch}': {err}"));
            assert!(
                bounds.size.width.0 > 0 && bounds.size.height.0 > 0,
                "{label}: empty raster bounds for '{ch}': {bounds:?}"
            );
            let (_size, bytes) = ts
                .rasterize_glyph(&params, bounds)
                .unwrap_or_else(|err| panic!("{label}: rasterize failed for '{ch}': {err}"));
            assert!(
                bytes.iter().any(|&b| b > 0),
                "{label}: rasterized bitmap for '{ch}' was completely empty"
            );
        }

        println!("{label}: verified non-empty CoreText rasterization for 'M' and '中'");
    }

    pub fn run() {
        let platform = gpui_platform_macos::MacPlatform::new(true);
        let ts: Arc<dyn PlatformTextSystem> = platform.text_system();

        let font_names = ts.all_font_names();
        assert!(
            !font_names.is_empty(),
            "AppleTextSystem::all_font_names() returned empty — check gpui_platform_macos font-kit feature"
        );
        println!("Enumerated {} macOS font descriptors", font_names.len());

        verify_font_renders_ascii_and_cjk(
            &ts,
            ".SystemUIFont",
            make_font(".SystemUIFont", None),
        );
        verify_font_renders_ascii_and_cjk(&ts, "Menlo", make_font("Menlo", None));

        if let Some(cjk) = ["PingFang SC", "Hiragino Sans GB", "Heiti SC", "STHeiti", "Songti SC"]
            .into_iter()
            .find(|candidate| font_names.iter().any(|name| name.eq_ignore_ascii_case(candidate)))
        {
            let font = make_font(
                "Helvetica Neue",
                Some(FontFallbacks::from_fonts(vec![cjk.to_owned()])),
            );
            verify_font_renders_ascii_and_cjk(&ts, &format!("Helvetica Neue + {cjk}"), font);
        } else {
            println!("No preferred CJK font family name matched; skipped explicit fallback check");
        }
    }
}
