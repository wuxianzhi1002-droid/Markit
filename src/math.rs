use ratex_layout::{LayoutOptions, layout, to_display_list};
use ratex_svg::{SvgOptions, render_to_svg};
use ratex_types::math_style::MathStyle;
use std::{collections::HashMap, sync::Arc};

const SVG_EM_IN_POINTS: f64 = 30.0;

#[derive(Clone)]
pub struct FormulaSvg {
    pub bytes: Arc<[u8]>,
    pub width_em: f32,
    pub height_em: f32,
}

#[derive(Default)]
pub struct MathCache {
    inline: HashMap<String, Option<FormulaSvg>>,
    display: HashMap<String, Option<FormulaSvg>>,
}

impl MathCache {
    /// Returns a color-agnostic SVG suitable for GPUI `svg().data(...).text_color(...)`,
    /// which tints monochrome SVG masks dynamically at GPU paint time.
    pub fn get(&mut self, tex: &str, display: bool) -> Option<&FormulaSvg> {
        let cache = if display {
            &mut self.display
        } else {
            &mut self.inline
        };
        if !cache.contains_key(tex) {
            let rendered = render_svg_raw(tex, display).map(|(svg, width_em, height_em)| {
                FormulaSvg {
                    bytes: svg.into_bytes().into(),
                    width_em,
                    height_em,
                }
            });
            cache.insert(tex.to_owned(), rendered);
        }
        cache.get(tex)?.as_ref()
    }

    pub fn width(&mut self, tex: &str, display: bool, size: f32) -> Option<f32> {
        self.get(tex, display).map(|f| f.width_em * size)
    }
}

pub fn render_svg_raw(tex: &str, display: bool) -> Option<(String, f32, f32)> {
    std::panic::catch_unwind(|| {
        let nodes = ratex_parser::parse(tex.trim()).ok()?;
        let layout = layout(
            &nodes,
            &LayoutOptions {
                style: if display {
                    MathStyle::Display
                } else {
                    MathStyle::Text
                },
                ..Default::default()
            },
        );
        let items = to_display_list(&layout);
        if items.items.is_empty() {
            return None;
        }
        let padding = if display { 4.0 } else { 1.0 };
        let padding_in_em = 2.0 * padding / SVG_EM_IN_POINTS;
        let width_em = (items.width + padding_in_em) as f32;
        let height_em = (items.height + items.depth + padding_in_em) as f32;
        if !width_em.is_finite() || !height_em.is_finite() || width_em <= 0.0 || height_em <= 0.0 {
            return None;
        }
        let svg = render_to_svg(
            &items,
            &SvgOptions {
                font_size: SVG_EM_IN_POINTS,
                padding,
                embed_glyphs: true,
                ..Default::default()
            },
        );
        Some((svg, width_em, height_em))
    })
    .ok()
    .flatten()
}

pub fn render_svg_colored(tex: &str, display: bool, rgb: [u8; 3]) -> Option<(String, (f32, f32))> {
    let hex = format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]);
    let (svg, w, h) = render_svg_raw(tex, display)?;
    Some((svg.replace("rgba(0,0,0,1)", &hex), (w, h)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_scientific_notation_and_display_math_as_paths() {
        for tex in [
            r"<400\ \mathrm{nm}",
            r"\mathrm{TiO_2}",
            r"\pm 250\ \mu\mathrm{m}",
            r"L_i = L_0 + x_i \tan\beta_x + y_i \tan\beta_y",
            r"<10^{-4}",
            r"\frac{\alpha}{\sqrt{2}}",
        ] {
            for display in [false, true] {
                let (svg, (w, h)) =
                    render_svg_colored(tex, display, [0x24, 0x29, 0x2f]).unwrap_or_else(|| panic!("{tex}"));
                assert!(svg.starts_with("<svg") && svg.contains("<path"), "{tex}");
                assert!(svg.contains("#24292f"), "{tex}");
                assert!(w > 0.0 && h > 0.0);
            }
        }
    }

    #[test]
    fn cache_reuses_color_agnostic_svg_bytes() {
        let mut cache = MathCache::default();
        let a = cache.get(r"\frac{1}{2}", false).unwrap().bytes.clone();
        let b = cache.get(r"\frac{1}{2}", false).unwrap().bytes.clone();
        assert!(Arc::ptr_eq(&a, &b));
    }
}
