use gpui::{
    App, Bounds, ClipboardItem, Context, Image, ImageFormat, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, ScrollDelta, ScrollEvent, Size, Window,
    div, img, point, prelude::*, px, rgba,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
use url::Url;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub path: PathBuf,
    pub caption: String,
}

impl Picture {
    pub fn new(document: &Path, destination: &str, alt: &str) -> Option<Self> {
        let path = Path::new(destination);
        let url = if path.is_absolute() && !destination.starts_with(r"\\") {
            Url::from_file_path(path).ok()?
        } else {
            Url::from_directory_path(document.parent()?)
                .ok()?
                .join(destination)
                .ok()?
        };
        if url.scheme() != "file" || url.host_str().is_some_and(|host| host != "localhost") {
            return None;
        }
        let path = url.to_file_path().ok()?;
        if !is_picture(&path) {
            return None;
        }
        let caption = if alt.trim().is_empty() {
            path.file_name()?.to_string_lossy().into_owned()
        } else {
            alt.to_owned()
        };
        Some(Self { path, caption })
    }
}

pub fn is_picture(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "ico" | "apng"
            )
        })
}

pub fn locate_label() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        "在访达中定位"
    }
    #[cfg(windows)]
    {
        "在资源管理器中定位"
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        "在文件管理器中定位"
    }
}

pub fn copy_picture(picture: &Picture, cx: &mut App) -> Result<(), String> {
    let bytes =
        fs::read(&picture.path).map_err(|error| format!("无法读取图片：{error}"))?;
    let format = match picture
        .path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("png" | "apng") => ImageFormat::Png,
        Some("jpg" | "jpeg") => ImageFormat::Jpeg,
        Some("gif") => ImageFormat::Gif,
        Some("webp") => ImageFormat::Webp,
        Some("bmp") => ImageFormat::Bmp,
        Some("ico") => ImageFormat::Ico,
        Some("svg") => ImageFormat::Svg,
        _ => return Err("不支持复制此图片格式。".to_owned()),
    };
    let image = Image::from_bytes(format, bytes);
    cx.write_to_clipboard(ClipboardItem::new_image(&image));
    Ok(())
}

pub fn copy_svg_bytes(bytes: &[u8], cx: &mut App) {
    let image = Image::from_bytes(ImageFormat::Svg, bytes.to_vec());
    cx.write_to_clipboard(ClipboardItem::new_image(&image));
}

pub fn probe_image_size(path: &Path) -> Option<(f32, f32)> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());
    if ext.as_deref() == Some("svg") {
        let text = fs::read_to_string(path).ok()?;
        return parse_svg_size(&text);
    }
    let (w, h) = image::image_dimensions(path).ok()?;
    (w > 0 && h > 0).then_some((w as f32, h as f32))
}

pub fn parse_svg_size(svg: &str) -> Option<(f32, f32)> {
    let lower = svg.to_ascii_lowercase();
    let tag_start = lower.find("<svg")?;
    let tag_end = tag_start + lower[tag_start..].find('>')?;
    let tag = &svg[tag_start..=tag_end];
    if let Some(vb) = extract_attr(tag, "viewBox") {
        let nums: Vec<f32> = vb
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse::<f32>().ok())
            .collect();
        if nums.len() == 4 && nums[2] > 0.0 && nums[3] > 0.0 {
            return Some((nums[2], nums[3]));
        }
    }
    let w = extract_attr(tag, "width").and_then(parse_svg_len)?;
    let h = extract_attr(tag, "height").and_then(parse_svg_len)?;
    (w > 0.0 && h > 0.0).then_some((w, h))
}

fn extract_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let needle = name.to_ascii_lowercase();
    let lower = tag.to_ascii_lowercase();
    let pos = lower.find(&needle)?;
    let rest = tag[pos + name.len()..].trim_start();
    let rest = rest.strip_prefix('=')?.trim_start();
    let quote = rest.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let inner = &rest[quote.len_utf8()..];
    let end = inner.find(quote)?;
    Some(&inner[..end])
}

fn parse_svg_len(raw: &str) -> Option<f32> {
    let s = raw.trim().trim_end_matches("px").trim_end_matches("pt");
    s.parse::<f32>().ok()
}

#[derive(Clone)]
pub enum LightboxSource {
    File(Picture),
    Svg {
        image: Arc<Image>,
        svg_bytes: Arc<[u8]>,
        mermaid_source: String,
        #[allow(dead_code)]
        caption: String,
    },
}

pub struct ImageViewer {
    pub source: LightboxSource,
    pub natural_size: (f32, f32),
    pub zoom: Option<f32>,
    pub pan: Point<Pixels>,
    dragging: bool,
    drag_moved: bool,
    drag_start: Point<Pixels>,
    pan_start: Point<Pixels>,
}

impl ImageViewer {
    pub fn new(picture: Picture) -> Self {
        let natural_size = probe_image_size(&picture.path).unwrap_or((800.0, 600.0));
        Self {
            source: LightboxSource::File(picture),
            natural_size,
            zoom: None,
            pan: point(px(0.0), px(0.0)),
            dragging: false,
            drag_moved: false,
            drag_start: point(px(0.0), px(0.0)),
            pan_start: point(px(0.0), px(0.0)),
        }
    }

    pub fn new_svg(
        image: Arc<Image>,
        svg_bytes: Arc<[u8]>,
        mermaid_source: String,
        caption: String,
        natural_size: (f32, f32),
    ) -> Self {
        Self {
            source: LightboxSource::Svg {
                image,
                svg_bytes,
                mermaid_source,
                caption,
            },
            natural_size: (natural_size.0.max(1.0), natural_size.1.max(1.0)),
            zoom: None,
            pan: point(px(0.0), px(0.0)),
            dragging: false,
            drag_moved: false,
            drag_start: point(px(0.0), px(0.0)),
            pan_start: point(px(0.0), px(0.0)),
        }
    }

    pub fn fit_zoom(&self, viewport: Size<Pixels>) -> f32 {
        let fit_w = (f32::from(viewport.width) - 72.0).max(120.0);
        let fit_h = (f32::from(viewport.height) - 72.0).max(120.0);
        (fit_w / self.natural_size.0.max(1.0))
            .min(fit_h / self.natural_size.1.max(1.0))
            .min(1.0)
    }

    pub fn current_zoom(&self, viewport: Size<Pixels>) -> f32 {
        self.zoom.unwrap_or_else(|| self.fit_zoom(viewport))
    }

    pub fn image_bounds(&self, viewport: Size<Pixels>) -> Bounds<Pixels> {
        let zoom = self.current_zoom(viewport);
        let w = px(self.natural_size.0 * zoom);
        let h = px(self.natural_size.1 * zoom);
        let cx = viewport.width * 0.5 + self.pan.x;
        let cy = viewport.height * 0.5 + self.pan.y;
        Bounds::new(point(cx - w * 0.5, cy - h * 0.5), Size { width: w, height: h })
    }

    pub fn reset_fit(&mut self) {
        self.zoom = None;
        self.pan = point(px(0.0), px(0.0));
    }

    pub fn toggle_fit_or_actual(&mut self) {
        if self.zoom.is_some() {
            self.zoom = None;
        } else {
            self.zoom = Some(1.0);
        }
        self.pan = point(px(0.0), px(0.0));
    }

    pub fn set_actual_size(&mut self) {
        self.zoom = Some(1.0);
        self.pan = point(px(0.0), px(0.0));
    }

    pub fn zoom_by_scroll(&mut self, event: &ScrollEvent, viewport: Size<Pixels>) {
        let dy = match event.delta {
            ScrollDelta::Pixels(p) => f32::from(p.y),
            ScrollDelta::Lines(l) => l.y * 28.0,
        };
        if dy == 0.0 {
            return;
        }
        let fit = self.fit_zoom(viewport);
        let old = self.current_zoom(viewport);
        let factor = (dy * 0.0025).exp();
        let new = (old * factor).clamp(fit.min(0.15), 12.0);
        let center = point(viewport.width * 0.5, viewport.height * 0.5);
        let cursor = point(event.position.x - center.x, event.position.y - center.y);
        let ratio = new / old;
        self.pan = point(
            cursor.x + (self.pan.x - cursor.x) * ratio,
            cursor.y + (self.pan.y - cursor.y) * ratio,
        );
        self.zoom = Some(new);
        self.clamp_pan(viewport);
    }

    fn clamp_pan(&mut self, viewport: Size<Pixels>) {
        let zoom = self.current_zoom(viewport);
        let iw = self.natural_size.0 * zoom;
        let ih = self.natural_size.1 * zoom;
        let max_x = ((iw + f32::from(viewport.width)) * 0.5 - 36.0).max(0.0);
        let max_y = ((ih + f32::from(viewport.height)) * 0.5 - 36.0).max(0.0);
        self.pan = point(
            px(f32::from(self.pan.x).clamp(-max_x, max_x)),
            px(f32::from(self.pan.y).clamp(-max_y, max_y)),
        );
    }

    pub fn handle_mouse_down(&mut self, event: &MouseDownEvent, viewport: Size<Pixels>) -> bool {
        if event.button != MouseButton::Left {
            return false;
        }
        let img_bounds = self.image_bounds(viewport);
        if img_bounds.contains(&event.position) {
            if event.click_count >= 2 {
                self.toggle_fit_or_actual();
                self.dragging = false;
                self.drag_moved = false;
            } else {
                self.dragging = true;
                self.drag_moved = false;
                self.drag_start = event.position;
                self.pan_start = self.pan;
            }
            return false;
        }
        // Clicked backdrop outside image -> signal close.
        true
    }

    pub fn handle_mouse_move(&mut self, event: &MouseMoveEvent, viewport: Size<Pixels>) -> bool {
        if !self.dragging {
            return false;
        }
        let dx = event.position.x - self.drag_start.x;
        let dy = event.position.y - self.drag_start.y;
        if f32::from(dx).abs() > 2.0 || f32::from(dy).abs() > 2.0 {
            self.drag_moved = true;
        }
        self.pan = point(self.pan_start.x + dx, self.pan_start.y + dy);
        self.clamp_pan(viewport);
        true
    }

    pub fn handle_mouse_up(&mut self, _event: &MouseUpEvent) {
        self.dragging = false;
        self.drag_moved = false;
    }

    pub fn render<T: Render + 'static>(
        &self,
        window: &Window,
        cx: &mut Context<T>,
        on_scroll: impl Fn(&mut T, &ScrollEvent, &mut Window, &mut Context<T>) + 'static,
        on_down: impl Fn(&mut T, &MouseDownEvent, &mut Window, &mut Context<T>) + 'static,
        on_move: impl Fn(&mut T, &MouseMoveEvent, &mut Window, &mut Context<T>) + 'static,
        on_up: impl Fn(&mut T, &MouseUpEvent, &mut Window, &mut Context<T>) + Clone + 'static,
        on_right_click: impl Fn(&mut T, &MouseDownEvent, &mut Window, &mut Context<T>) + 'static,
    ) -> impl IntoElement {
        let viewport = window.viewport_size();
        let bounds = self.image_bounds(viewport);
        let pct = format!("{:.0}%", self.current_zoom(viewport) * 100.0);
        let content = match &self.source {
            LightboxSource::File(pic) => img(pic.path.clone()).size_full().into_any_element(),
            LightboxSource::Svg { image, .. } => div()
                .size_full()
                .rounded(px(8.0))
                .overflow_hidden()
                .child(img(image.clone()).size_full())
                .into_any_element(),
        };

        div()
            .id("markit-lightbox")
            .occlude()
            .absolute()
            .inset_0()
            .bg(rgba(0x000000c0))
            .on_scroll(cx.listener(on_scroll))
            .on_mouse_down(MouseButton::Left, cx.listener(on_down))
            .on_mouse_down(MouseButton::Right, cx.listener(on_right_click))
            .on_mouse_move(cx.listener(on_move))
            .on_mouse_up(MouseButton::Left, cx.listener(on_up.clone()))
            .on_mouse_up_out(MouseButton::Left, cx.listener(on_up))
            .child(
                div()
                    .absolute()
                    .left(bounds.origin.x)
                    .top(bounds.origin.y)
                    .w(bounds.size.width)
                    .h(bounds.size.height)
                    .cursor(if self.dragging {
                        gpui::CursorStyle::ClosedHand
                    } else {
                        gpui::CursorStyle::OpenHand
                    })
                    .child(content),
            )
            .child(
                div()
                    .absolute()
                    .left(px(16.0))
                    .bottom(px(14.0))
                    .text_size(px(13.0))
                    .text_color(rgba(0xffffffc8))
                    .child(pct),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_markdown_image_paths_relative_to_the_document() {
        let folder = tempfile::tempdir().unwrap();
        let document = folder.path().join("笔记.md");
        let picture = Picture::new(&document, "assets/%E5%9B%BE%201.svg", "").unwrap();
        assert_eq!(picture.path, folder.path().join("assets/图 1.svg"));
        assert_eq!(picture.caption, "图 1.svg");
        assert!(Picture::new(&document, "https://example.com/sample.png", "").is_none());
        assert!(Picture::new(&document, "file://server/share/sample.png", "").is_none());
        assert!(Picture::new(&document, "asset.cmd", "").is_none());
    }

    #[test]
    fn parses_svg_viewbox_and_dimensions() {
        assert_eq!(
            parse_svg_size(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 180">"#),
            Some((320.0, 180.0))
        );
        assert_eq!(
            parse_svg_size(r#"<svg width="120px" height="80px">"#),
            Some((120.0, 80.0))
        );
    }

    #[test]
    fn lightbox_closes_on_backdrop_click_only_not_image_click() {
        let pic = Picture {
            path: PathBuf::from("demo.png"),
            caption: "demo.png".to_owned(),
        };
        let mut viewer = ImageViewer::new(pic);
        viewer.natural_size = (400.0, 300.0);
        let viewport = Size {
            width: px(1000.0),
            height: px(800.0),
        };
        let inside = MouseDownEvent {
            button: MouseButton::Left,
            position: point(px(500.0), px(400.0)),
            modifiers: Default::default(),
            click_count: 1,
            first_mouse: false,
        };
        assert!(!viewer.handle_mouse_down(&inside, viewport));

        let outside = MouseDownEvent {
            button: MouseButton::Left,
            position: point(px(20.0), px(20.0)),
            modifiers: Default::default(),
            click_count: 1,
            first_mouse: false,
        };
        assert!(viewer.handle_mouse_down(&outside, viewport));
    }
}
