use crate::{
    document::{Node, Section, heading_depth},
    math::MathCache,
    media::Picture,
    mermaid::{self, MermaidCache},
    selection::{self, DocSelection, HitRegistry},
    theme::ResolvedTheme,
};
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, CursorStyle, DispatchPhase, Element, ElementId, Font,
    FontStyle, FontWeight, GlobalElementId, Hitbox, HitboxBehavior, Hsla, InspectorElementId,
    IntoElement, LayoutId, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point, ShapedLine,
    SharedString, StrikethroughStyle, Style, StyledText, TextAlign, TextRun,
    TransformationMatrix, Window, WindowTextSystem, div, fill, img, point, prelude::*, px,
    relative, size, svg,
};
use pulldown_cmark::{CodeBlockKind, Event, Tag};
use regex::Regex;
use std::{
    cell::RefCell,
    collections::HashSet,
    hash::{DefaultHasher, Hash, Hasher},
    ops::Range,
    path::Path,
    rc::Rc,
    sync::Arc,
};

#[derive(Clone, Debug)]
pub enum ReaderEvent {
    OpenExternal(String),
    PreviewPicture(Picture),
    PictureContextMenu(Picture, Point<Pixels>),
    FormulaContextMenu(String, Point<Pixels>),
    ToggleMermaidSource(u64),
    PreviewMermaid {
        image: Arc<gpui::Image>,
        svg_bytes: Arc<[u8]>,
        source: String,
        natural_size: (f32, f32),
    },
    MermaidContextMenu {
        image: Arc<gpui::Image>,
        svg_bytes: Arc<[u8]>,
        source: String,
        natural_size: (f32, f32),
        position: Point<Pixels>,
    },
}

#[derive(Clone, Copy)]
struct InlineStyle {
    bold: bool,
    italic: bool,
    strike: bool,
    size: f32,
    color: Option<Hsla>,
}

pub struct HitRegistryReset {
    pub registry: Rc<RefCell<HitRegistry>>,
    pub child: AnyElement,
}

impl Element for HitRegistryReset {
    type RequestLayoutState = LayoutId;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, LayoutId) {
        let child_id = self.child.request_layout(window, cx);
        (child_id, child_id)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut LayoutId,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.registry.borrow_mut().begin_frame(bounds);
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut LayoutId,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

struct SectionHitScope {
    section_ix: usize,
    registry: Rc<RefCell<HitRegistry>>,
    child: AnyElement,
}

impl Element for SectionHitScope {
    type RequestLayoutState = LayoutId;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, LayoutId) {
        let child_id = self.child.request_layout(window, cx);
        (child_id, child_id)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _: &mut LayoutId,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.registry.borrow_mut().clear_section(self.section_ix);
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut LayoutId,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

struct TextHitRecorder {
    section_ix: usize,
    seg_ix: usize,
    layout: gpui::TextLayout,
    text_len: usize,
    registry: Rc<RefCell<HitRegistry>>,
    child: AnyElement,
}

impl Element for TextHitRecorder {
    type RequestLayoutState = LayoutId;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, LayoutId) {
        let child_id = self.child.request_layout(window, cx);
        (child_id, child_id)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _: &mut LayoutId,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.prepaint(window, cx);
        self.registry.borrow_mut().register_text(
            self.section_ix,
            self.seg_ix,
            self.layout.clone(),
            self.text_len,
        );
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut LayoutId,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

struct HitRecorder {
    section_ix: usize,
    seg_ix: usize,
    registry: Rc<RefCell<HitRegistry>>,
    child: AnyElement,
}

impl Element for HitRecorder {
    type RequestLayoutState = LayoutId;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, LayoutId) {
        let child_id = self.child.request_layout(window, cx);
        (child_id, child_id)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut LayoutId,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.registry
            .borrow_mut()
            .register_formula(self.section_ix, self.seg_ix, bounds);
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut LayoutId,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

struct InlineFlow {
    text: String,
    runs: Vec<TextRun>,
    link_ranges: Vec<(Range<usize>, String)>,
}

impl InlineFlow {
    fn new() -> Self {
        Self {
            text: String::new(),
            runs: Vec::new(),
            link_ranges: Vec::new(),
        }
    }

    fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    fn push(
        &mut self,
        s: &str,
        font: Font,
        color: Hsla,
        background_color: Option<Hsla>,
        strike: bool,
        link: Option<&str>,
    ) {
        if s.is_empty() {
            return;
        }
        let start = self.text.len();
        self.text.push_str(s);
        let end = self.text.len();
        if let Some(url) = link {
            self.link_ranges.push((start..end, url.to_owned()));
        }
        let strikethrough = strike.then_some(StrikethroughStyle {
            thickness: px(1.0),
            color: Some(color),
        });
        if let Some(last) = self.runs.last_mut()
            && last.font == font
            && last.color == color
            && last.background_color == background_color
            && last.strikethrough == strikethrough
            && last.underline.is_none()
        {
            last.len += s.len();
            return;
        }
        self.runs.push(TextRun {
            len: s.len(),
            font,
            color,
            background_color,
            underline: None,
            strikethrough,
        });
    }
}

#[derive(Clone)]
enum FlowItem {
    Text {
        seg_ix: usize,
        text: String,
        runs: Vec<TextRun>,
        links: Vec<(Range<usize>, String)>,
        font_size: Pixels,
    },
    Formula {
        seg_ix: usize,
        tex: String,
        svg_key: SharedString,
        bytes: Arc<[u8]>,
        width: Pixels,
        height: Pixels,
        color: Hsla,
        selected: bool,
    },
}

enum PlacedPiece {
    TextSlice {
        x: Pixels,
        seg_ix: usize,
        byte_base: usize,
        text_len: usize,
        shaped: ShapedLine,
        links: Vec<(Range<usize>, String)>,
    },
    Formula {
        x: Pixels,
        seg_ix: usize,
        tex: String,
        svg_key: SharedString,
        bytes: Arc<[u8]>,
        width: Pixels,
        height: Pixels,
        color: Hsla,
        selected: bool,
    },
}

struct FlowLine {
    y: Pixels,
    height: Pixels,
    pieces: Vec<PlacedPiece>,
}

struct FlowLayout {
    wrap_width: Pixels,
    total_height: Pixels,
    lines: Vec<FlowLine>,
}

struct InlineFlowElement {
    section_ix: usize,
    items: Rc<Vec<FlowItem>>,
    base_line_height: Pixels,
    fallback_max_width: Pixels,
    selection_bg: Hsla,
    registry: Rc<RefCell<HitRegistry>>,
    on_event: ReaderCallback,
    layout_cache: Rc<RefCell<Option<FlowLayout>>>,
    click_down: Rc<RefCell<Option<Point<Pixels>>>>,
}

struct InlineFlowPrepaint {
    hitbox: Hitbox,
    formula_rects: Rc<Vec<(Bounds<Pixels>, String)>>,
    link_slices: Rc<Vec<(Bounds<Pixels>, ShapedLine, usize, Vec<(Range<usize>, String)>)>>,
}

impl InlineFlowElement {
    fn ensure_layout(&self, wrap_width: Pixels, text_system: &WindowTextSystem) -> FlowLayout {
        layout_inline_flow(&self.items, wrap_width, self.base_line_height, text_system)
    }
}

impl Element for InlineFlowElement {
    type RequestLayoutState = ();
    type PrepaintState = InlineFlowPrepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        let items = self.items.clone();
        let base_lh = self.base_line_height;
        let fallback_w = self.fallback_max_width;
        let cache = self.layout_cache.clone();
        let layout_id = window.request_measured_layout(style, move |known, avail, window, _cx| {
            let wrap_w = known
                .width
                .or_else(|| match avail.width {
                    AvailableSpace::Definite(w) => Some(w),
                    _ => None,
                })
                .unwrap_or(fallback_w)
                .max(px(24.0));
            let text_sys = window.text_system().clone();
            let flow = layout_inline_flow(&items, wrap_w, base_lh, &text_sys);
            let measured = size(wrap_w, flow.total_height);
            *cache.borrow_mut() = Some(flow);
            measured
        });
        let _ = cx;
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        _cx: &mut App,
    ) -> InlineFlowPrepaint {
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let width = bounds.size.width.max(px(24.0));
        let needs_relayout = self
            .layout_cache
            .borrow()
            .as_ref()
            .is_none_or(|l| (f32::from(l.wrap_width) - f32::from(width)).abs() > 0.75);
        if needs_relayout {
            let text_sys = window.text_system().clone();
            let flow = self.ensure_layout(width, &text_sys);
            *self.layout_cache.borrow_mut() = Some(flow);
        }

        let mut formula_rects = Vec::new();
        let mut link_slices = Vec::new();
        let mut reg = self.registry.borrow_mut();

        if let Some(flow) = self.layout_cache.borrow().as_ref() {
            for line in &flow.lines {
                for piece in &line.pieces {
                    match piece {
                        PlacedPiece::TextSlice {
                            x,
                            seg_ix,
                            byte_base,
                            text_len,
                            shaped,
                            links,
                        } => {
                            let y_off = (line.height - self.base_line_height) * 0.5;
                            let hit_bounds = Bounds::new(
                                point(bounds.left() + *x, bounds.top() + line.y),
                                size(shaped.width().max(px(1.0)), line.height),
                            );
                            let link_bounds = Bounds::new(
                                point(bounds.left() + *x, bounds.top() + line.y + y_off),
                                size(shaped.width().max(px(1.0)), self.base_line_height),
                            );
                            reg.register_shaped_slice(
                                self.section_ix,
                                *seg_ix,
                                hit_bounds,
                                shaped.clone(),
                                *byte_base,
                                *text_len,
                            );
                            if !links.is_empty() {
                                link_slices.push((link_bounds, shaped.clone(), *byte_base, links.clone()));
                            }
                        }
                        PlacedPiece::Formula {
                            x,
                            seg_ix,
                            tex,
                            width: fw,
                            height: fh,
                            ..
                        } => {
                            let y_off = (line.height - *fh) * 0.5;
                            let hit_bounds = Bounds::new(
                                point(bounds.left() + *x, bounds.top() + line.y),
                                size(*fw, line.height),
                            );
                            let f_bounds = Bounds::new(
                                point(bounds.left() + *x, bounds.top() + line.y + y_off),
                                size(*fw, *fh),
                            );
                            reg.register_formula(self.section_ix, *seg_ix, hit_bounds);
                            formula_rects.push((f_bounds, tex.clone()));
                        }
                    }
                }
            }
        }

        InlineFlowPrepaint {
            hitbox,
            formula_rects: Rc::new(formula_rects),
            link_slices: Rc::new(link_slices),
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        prepaint: &mut InlineFlowPrepaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(flow) = self.layout_cache.borrow().as_ref() {
            for line in &flow.lines {
                for piece in &line.pieces {
                    match piece {
                        PlacedPiece::TextSlice { x, shaped, .. } => {
                            let y_off = (line.height - self.base_line_height) * 0.5;
                            let origin = point(bounds.left() + *x, bounds.top() + line.y + y_off);
                            let _ = shaped.paint_background(
                                origin,
                                self.base_line_height,
                                TextAlign::Left,
                                None,
                                window,
                                cx,
                            );
                            let _ = shaped.paint(
                                origin,
                                self.base_line_height,
                                TextAlign::Left,
                                None,
                                window,
                                cx,
                            );
                        }
                        PlacedPiece::Formula {
                            x,
                            svg_key,
                            bytes,
                            width: fw,
                            height: fh,
                            color,
                            selected,
                            ..
                        } => {
                            let y_off = (line.height - *fh) * 0.5;
                            let rect = Bounds::new(
                                point(bounds.left() + *x, bounds.top() + line.y + y_off),
                                size(*fw, *fh),
                            );
                            if *selected {
                                window.paint_quad(fill(rect, self.selection_bg));
                            }
                            let _ = window.paint_svg(
                                rect,
                                svg_key.clone(),
                                Some(bytes),
                                TransformationMatrix::unit(),
                                *color,
                                cx,
                            );
                        }
                    }
                }
            }
        }

        if !prepaint.formula_rects.is_empty() {
            let hb = prepaint.hitbox.clone();
            let formulas = prepaint.formula_rects.clone();
            let on_ev = self.on_event.clone();
            window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble
                    && ev.button == MouseButton::Right
                    && hb.is_hovered(window)
                {
                    for (rect, tex) in formulas.iter() {
                        if rect.contains(&ev.position) {
                            cx.stop_propagation();
                            on_ev(ReaderEvent::FormulaContextMenu(tex.clone(), ev.position), window, cx);
                            return;
                        }
                    }
                }
            });
        }

        if !prepaint.link_slices.is_empty() {
            let hb_down = prepaint.hitbox.clone();
            let down_pos = self.click_down.clone();
            window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, _cx| {
                if phase == DispatchPhase::Bubble
                    && ev.button == MouseButton::Left
                    && hb_down.is_hovered(window)
                {
                    *down_pos.borrow_mut() = Some(ev.position);
                }
            });

            let hb_up = prepaint.hitbox.clone();
            let down_pos = self.click_down.clone();
            let links = prepaint.link_slices.clone();
            let on_ev = self.on_event.clone();
            window.on_mouse_event(move |ev: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble && ev.button == MouseButton::Left {
                    let start = down_pos.borrow_mut().take();
                    if let Some(start_pt) = start
                        && hb_up.is_hovered(window)
                        && (f32::from(ev.position.x - start_pt.x)).abs() < 4.0
                        && (f32::from(ev.position.y - start_pt.y)).abs() < 4.0
                    {
                        for (rect, shaped, base, ranges) in links.iter() {
                            if rect.contains(&ev.position) {
                                let local = shaped.closest_index_for_x(ev.position.x - rect.left());
                                let byte_ix = base + local;
                                for (range, url) in ranges {
                                    if range.start <= byte_ix
                                        && byte_ix < range.end
                                        && (url.starts_with("https://")
                                            || url.starts_with("http://"))
                                    {
                                        on_ev(ReaderEvent::OpenExternal(url.clone()), window, cx);
                                        return;
                                    }
                                }
                            }
                        }
                    }
                }
            });
        }
    }
}

fn layout_inline_flow(
    items: &[FlowItem],
    wrap_width: Pixels,
    base_lh: Pixels,
    text_system: &WindowTextSystem,
) -> FlowLayout {
    let mut lines = Vec::<FlowLine>::new();
    let mut cur_pieces = Vec::<PlacedPiece>::new();
    let mut cur_x = px(0.0);
    let mut cur_h = base_lh;
    let mut cur_y = px(0.0);

    let flush_line = |lines: &mut Vec<FlowLine>,
                      cur_pieces: &mut Vec<PlacedPiece>,
                      cur_x: &mut Pixels,
                      cur_h: &mut Pixels,
                      cur_y: &mut Pixels| {
        if !cur_pieces.is_empty() {
            lines.push(FlowLine {
                y: *cur_y,
                height: *cur_h,
                pieces: std::mem::take(cur_pieces),
            });
            *cur_y += *cur_h;
            *cur_x = px(0.0);
            *cur_h = base_lh;
        }
    };

    for item in items {
        match item {
            FlowItem::Formula {
                seg_ix,
                tex,
                svg_key,
                bytes,
                width,
                height,
                color,
                selected,
            } => {
                let scale = if *width > wrap_width && *width > px(1.0) {
                    f32::from(wrap_width) / f32::from(*width)
                } else {
                    1.0
                };
                let fw = *width * scale;
                let fh = *height * scale;
                if cur_x > px(0.0) && cur_x + fw > wrap_width + px(0.5) {
                    flush_line(&mut lines, &mut cur_pieces, &mut cur_x, &mut cur_h, &mut cur_y);
                }
                cur_pieces.push(PlacedPiece::Formula {
                    x: cur_x,
                    seg_ix: *seg_ix,
                    tex: tex.clone(),
                    svg_key: svg_key.clone(),
                    bytes: bytes.clone(),
                    width: fw,
                    height: fh,
                    color: *color,
                    selected: *selected,
                });
                cur_x += fw;
                cur_h = cur_h.max(fh + px(2.0));
            }
            FlowItem::Text {
                seg_ix,
                text,
                runs,
                links,
                font_size,
            } => {
                let total_len = text.len();
                let mut offset = 0usize;
                for raw_chunk in text.split('\n') {
                    let chunk_end = offset + raw_chunk.len();
                    let mut pos = offset;
                    let mut chunk_iter_count = 0usize;
                    while pos < chunk_end {
                        chunk_iter_count += 1;
                        if chunk_iter_count > 1024 {
                            break;
                        }
                        let rem = &text[pos..chunk_end];
                        if rem.is_empty() {
                            break;
                        }
                        let rem_runs = slice_runs(runs, pos..chunk_end);
                        let avail = (wrap_width - cur_x).max(px(1.0));
                        let wrapped = text_system
                            .shape_text(
                                SharedString::from(rem.to_owned()),
                                *font_size,
                                &rem_runs,
                                Some(avail),
                                None,
                            )
                            .ok()
                            .and_then(|mut lines| lines.drain(..).next());

                        if cur_x > px(0.0) {
                            let first_end = wrapped
                                .as_ref()
                                .and_then(|w| {
                                    w.wrap_boundaries().first().map(|b| {
                                        w.runs()[b.run_ix].glyphs[b.glyph_ix].index
                                    })
                                })
                                .unwrap_or(rem.len());
                            let first_end = clamp_char_boundary(rem, first_end);
                            if first_end == rem.len() {
                                let shaped = text_system.shape_line(
                                    SharedString::from(rem.to_owned()),
                                    *font_size,
                                    &rem_runs,
                                    None,
                                );
                                if shaped.width() <= avail + px(1.5) {
                                    let w = shaped.width();
                                    cur_pieces.push(PlacedPiece::TextSlice {
                                        x: cur_x,
                                        seg_ix: *seg_ix,
                                        byte_base: pos,
                                        text_len: total_len,
                                        shaped,
                                        links: links.clone(),
                                    });
                                    cur_x += w;
                                    pos = chunk_end;
                                } else {
                                    flush_line(
                                        &mut lines,
                                        &mut cur_pieces,
                                        &mut cur_x,
                                        &mut cur_h,
                                        &mut cur_y,
                                    );
                                }
                            } else if first_end > 0 {
                                let slice_text = &rem[..first_end];
                                let slice_r = slice_runs(runs, pos..pos + first_end);
                                let shaped = text_system.shape_line(
                                    SharedString::from(slice_text.to_owned()),
                                    *font_size,
                                    &slice_r,
                                    None,
                                );
                                if shaped.width() <= avail + px(1.5) {
                                    cur_pieces.push(PlacedPiece::TextSlice {
                                        x: cur_x,
                                        seg_ix: *seg_ix,
                                        byte_base: pos,
                                        text_len: total_len,
                                        shaped,
                                        links: links.clone(),
                                    });
                                    flush_line(
                                        &mut lines,
                                        &mut cur_pieces,
                                        &mut cur_x,
                                        &mut cur_h,
                                        &mut cur_y,
                                    );
                                    pos += first_end;
                                } else {
                                    flush_line(
                                        &mut lines,
                                        &mut cur_pieces,
                                        &mut cur_x,
                                        &mut cur_h,
                                        &mut cur_y,
                                    );
                                }
                            } else {
                                flush_line(
                                    &mut lines,
                                    &mut cur_pieces,
                                    &mut cur_x,
                                    &mut cur_h,
                                    &mut cur_y,
                                );
                            }
                        } else {
                            // cur_x == 0: lay out all visual sub-lines returned by shape_text
                            let mut boundaries = Vec::<usize>::new();
                            if let Some(w) = wrapped.as_ref() {
                                for b in w.wrap_boundaries() {
                                    let idx = clamp_char_boundary(
                                        rem,
                                        w.runs()[b.run_ix].glyphs[b.glyph_ix].index,
                                    );
                                    if idx > 0
                                        && idx < rem.len()
                                        && boundaries.last().copied() != Some(idx)
                                    {
                                        boundaries.push(idx);
                                    }
                                }
                            }
                            boundaries.push(rem.len());
                            let mut sub_start = 0usize;
                            let last_idx = boundaries.len() - 1;
                            for (bi, &sub_end) in boundaries.iter().enumerate() {
                                let safe_end = if sub_end <= sub_start {
                                    rem[sub_start..]
                                        .chars()
                                        .next()
                                        .map(|c| sub_start + c.len_utf8())
                                        .unwrap_or(rem.len())
                                } else {
                                    sub_end
                                };
                                let slice_text = &rem[sub_start..safe_end];
                                if !slice_text.is_empty() {
                                    let slice_r =
                                        slice_runs(runs, pos + sub_start..pos + safe_end);
                                    let shaped = text_system.shape_line(
                                        SharedString::from(slice_text.to_owned()),
                                        *font_size,
                                        &slice_r,
                                        None,
                                    );
                                    let w = shaped.width();
                                    cur_pieces.push(PlacedPiece::TextSlice {
                                        x: cur_x,
                                        seg_ix: *seg_ix,
                                        byte_base: pos + sub_start,
                                        text_len: total_len,
                                        shaped,
                                        links: links.clone(),
                                    });
                                    cur_x += w;
                                }
                                if bi < last_idx {
                                    flush_line(
                                        &mut lines,
                                        &mut cur_pieces,
                                        &mut cur_x,
                                        &mut cur_h,
                                        &mut cur_y,
                                    );
                                }
                                sub_start = safe_end;
                            }
                            pos = chunk_end;
                        }
                    }

                    // Move to next line on explicit hard break '\n'
                    if chunk_end < total_len {
                        flush_line(&mut lines, &mut cur_pieces, &mut cur_x, &mut cur_h, &mut cur_y);
                        offset = chunk_end + 1;
                    } else {
                        offset = chunk_end;
                    }
                }
            }
        }
    }

    flush_line(&mut lines, &mut cur_pieces, &mut cur_x, &mut cur_h, &mut cur_y);
    FlowLayout {
        wrap_width,
        total_height: cur_y.max(base_lh),
        lines,
    }
}

fn clamp_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

pub fn slice_runs(runs: &[TextRun], range: Range<usize>) -> Vec<TextRun> {
    if range.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut cursor = 0usize;
    for run in runs {
        let end = cursor + run.len;
        if end <= range.start {
            cursor = end;
            continue;
        }
        if cursor >= range.end {
            break;
        }
        let a = range.start.max(cursor);
        let b = range.end.min(end);
        if b > a {
            out.push(TextRun {
                len: b - a,
                ..run.clone()
            });
        }
        cursor = end;
    }
    out
}

pub type ReaderCallback = Rc<dyn Fn(ReaderEvent, &mut Window, &mut App)>;

pub struct RenderCtx<'a> {
    pub doc_path: &'a Path,
    pub theme: &'a ResolvedTheme,
    pub zoom: f32,
    pub max_width: f32,
    pub section_ix: usize,
    pub seg_ix: usize,
    pub math: &'a mut MathCache,
    pub mermaid: &'a mut MermaidCache,
    pub mermaid_show_source: &'a HashSet<u64>,
    pub search: Option<&'a Regex>,
    pub selection: &'a DocSelection,
    pub registry: &'a Rc<RefCell<HitRegistry>>,
    pub on_event: &'a ReaderCallback,
}

pub fn render_section(
    section: &Section,
    section_ix: usize,
    is_last: bool,
    doc_path: &Path,
    theme: &ResolvedTheme,
    zoom: f32,
    max_width: f32,
    math: &mut MathCache,
    mermaid: &mut MermaidCache,
    mermaid_show_source: &HashSet<u64>,
    search: Option<&Regex>,
    selection: &DocSelection,
    registry: &Rc<RefCell<HitRegistry>>,
    on_event: &ReaderCallback,
) -> AnyElement {
    let mut ctx = RenderCtx {
        doc_path,
        theme,
        zoom,
        max_width,
        section_ix,
        seg_ix: 0,
        math,
        mermaid,
        mermaid_show_source,
        search,
        selection,
        registry,
        on_event,
    };
    let elem = render_block(&mut ctx, &section.node, None);
    let gap = if is_last {
        px(36.0 * zoom)
    } else {
        px(theme.paragraph_gap * zoom)
    };
    SectionHitScope {
        section_ix,
        registry: registry.clone(),
        child: div().w_full().pb(gap).child(elem).into_any_element(),
    }
    .into_any_element()
}

fn render_block(ctx: &mut RenderCtx<'_>, node: &Node, text_color: Option<Hsla>) -> AnyElement {
    match node {
        Node::Group(Tag::Heading { level, .. }, children) => {
            let depth = heading_depth(*level);
            let scale = match depth {
                0 => 2.0,
                1 => 1.5,
                2 => 1.25,
                3 => 1.05,
                4 => 1.0,
                _ => 0.94,
            };
            let top_gap = match depth {
                0 => 6.0,
                1 => 18.0,
                2 => 14.0,
                _ => 10.0,
            };
            let size = ctx.theme.body_size * scale * ctx.zoom;
            let style = InlineStyle {
                bold: true,
                italic: false,
                strike: false,
                size,
                color: Some(ctx.theme.strong),
            };
            div()
                .w_full()
                .pt(px(top_gap * ctx.zoom))
                .child(render_inline_row(ctx, children, style, 1.25))
                .into_any_element()
        }
        Node::Group(Tag::Paragraph, children) => {
            let style = InlineStyle {
                bold: false,
                italic: false,
                strike: false,
                size: ctx.theme.body_size * ctx.zoom,
                color: text_color,
            };
            render_inline_row(ctx, children, style, ctx.theme.line_height)
        }
        Node::Group(Tag::BlockQuote(_), children) => {
            let mut body = div().flex().flex_col().gap(px(8.0 * ctx.zoom)).w_full();
            for (i, child) in children.iter().enumerate() {
                if i > 0 {
                    ctx.seg_ix += 1;
                }
                body = body.child(render_block(ctx, child, Some(ctx.theme.muted)));
            }
            div()
                .w_full()
                .bg(ctx.theme.quote_bg)
                .border_l_4()
                .border_color(ctx.theme.quote_border)
                .rounded_md()
                .px(px(14.0 * ctx.zoom))
                .py(px(10.0 * ctx.zoom))
                .child(body)
                .into_any_element()
        }
        Node::Group(Tag::List(start), items) => {
            let mut list_div = div().flex().flex_col().gap(px(5.0 * ctx.zoom)).w_full();
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    ctx.seg_ix += 1;
                }
                let marker = start.map_or_else(
                    || "•".to_owned(),
                    |first| format!("{}.", first + i as u64),
                );
                let marker_el = div()
                    .w(px(22.0 * ctx.zoom))
                    .flex_shrink_0()
                    .text_size(px(ctx.theme.body_size * ctx.zoom))
                    .line_height(px(ctx.theme.body_size * ctx.theme.line_height * ctx.zoom))
                    .text_color(ctx.theme.muted)
                    .child(marker);
                let prev_max = ctx.max_width;
                ctx.max_width = (prev_max - 22.0 * ctx.zoom).max(40.0);
                let item_el = div()
                    .flex_1()
                    .min_w_0()
                    .child(render_block(ctx, item, text_color));
                ctx.max_width = prev_max;
                list_div = list_div.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_start()
                        .w_full()
                        .child(marker_el)
                        .child(item_el),
                );
            }
            list_div.into_any_element()
        }
        Node::Group(Tag::Item, children) => {
            let mut container = div().flex().flex_col().gap(px(4.0 * ctx.zoom)).w_full();
            let mut start = 0;
            let mut first = true;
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
                if !first {
                    ctx.seg_ix += 1;
                }
                first = false;
                if end > 0 {
                    let style = InlineStyle {
                        bold: false,
                        italic: false,
                        strike: false,
                        size: ctx.theme.body_size * ctx.zoom,
                        color: text_color,
                    };
                    container = container.child(render_inline_row(
                        ctx,
                        &children[start..start + end],
                        style,
                        ctx.theme.line_height,
                    ));
                    start += end;
                } else {
                    container = container.child(render_block(ctx, &children[start], text_color));
                    start += 1;
                }
            }
            container.into_any_element()
        }
        Node::Group(Tag::CodeBlock(kind), children) => {
            let mut text = String::new();
            for child in children {
                child.append_text(&mut text);
            }
            let code = text.trim_end_matches('\n').to_owned();
            let lang = match kind {
                CodeBlockKind::Fenced(l) if !l.is_empty() => Some(l.to_string()),
                _ => None,
            };
            if lang
                .as_deref()
                .is_some_and(|l| l.trim().eq_ignore_ascii_case("mermaid"))
            {
                return render_mermaid_block(ctx, &code);
            }
            let code_size = ctx.theme.code_size * ctx.zoom;
            let code_lh = code_size * 1.5;
            let mut block = div()
                .w_full()
                .bg(ctx.theme.code_bg)
                .border_1()
                .border_color(ctx.theme.line)
                .rounded_md()
                .px(px(14.0 * ctx.zoom))
                .py(px(11.0 * ctx.zoom))
                .flex()
                .flex_col()
                .gap(px(4.0 * ctx.zoom));
            if let Some(lang) = lang {
                block = block.child(
                    div()
                        .text_size(px(12.0 * ctx.zoom))
                        .font(ctx.theme.mono_font_spec(FontWeight::NORMAL, FontStyle::Normal))
                        .text_color(ctx.theme.muted)
                        .child(lang),
                );
            }
            if !code.is_empty() {
                let seg_ix = ctx.seg_ix;
                ctx.seg_ix += 1;
                let font = ctx.theme.mono_font_spec(FontWeight::NORMAL, FontStyle::Normal);
                let runs = vec![TextRun {
                    len: code.len(),
                    font,
                    color: ctx.theme.text,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                }];
                let runs = decorate_runs(
                    &code,
                    runs,
                    ctx.search,
                    ctx.theme.search_match_bg,
                    ctx.selection
                        .selected_byte_range(ctx.section_ix, seg_ix, code.len()),
                    ctx.theme.selection_bg,
                );
                let styled = StyledText::new(SharedString::from(code.clone())).with_runs(runs);
                let layout = styled.layout().clone();
                block = block.child(TextHitRecorder {
                    section_ix: ctx.section_ix,
                    seg_ix,
                    layout,
                    text_len: code.len(),
                    registry: ctx.registry.clone(),
                    child: div()
                        .w_full()
                        .text_size(px(code_size))
                        .line_height(px(code_lh))
                        .font(ctx.theme.mono_font_spec(FontWeight::NORMAL, FontStyle::Normal))
                        .child(styled)
                        .into_any_element(),
                });
            }
            block.into_any_element()
        }
        Node::Group(Tag::Table(alignments), rows) => render_table(ctx, alignments.len(), rows),
        Node::Group(Tag::FootnoteDefinition(label), children) => {
            let mut body = div()
                .flex()
                .flex_col()
                .gap(px(4.0 * ctx.zoom))
                .flex_1()
                .min_w_0();
            for (i, child) in children.iter().enumerate() {
                if i > 0 {
                    ctx.seg_ix += 1;
                }
                body = body.child(render_block(ctx, child, Some(ctx.theme.muted)));
            }
            div()
                .flex()
                .flex_row()
                .gap(px(6.0 * ctx.zoom))
                .w_full()
                .text_size(px(ctx.theme.body_size * 0.9 * ctx.zoom))
                .child(div().text_color(ctx.theme.accent).child(format!("[{label}]")))
                .child(body)
                .into_any_element()
        }
        Node::Group(_, children) => {
            let style = InlineStyle {
                bold: false,
                italic: false,
                strike: false,
                size: ctx.theme.body_size * ctx.zoom,
                color: text_color,
            };
            render_inline_row(ctx, children, style, ctx.theme.line_height)
        }
        Node::Leaf(Event::Rule) => div()
            .w_full()
            .py(px(10.0 * ctx.zoom))
            .child(div().w_full().h(px(1.0)).bg(ctx.theme.line))
            .into_any_element(),
        _ => {
            let style = InlineStyle {
                bold: false,
                italic: false,
                strike: false,
                size: ctx.theme.body_size * ctx.zoom,
                color: text_color,
            };
            render_inline_row(
                ctx,
                std::slice::from_ref(node),
                style,
                ctx.theme.line_height,
            )
        }
    }
}

fn render_inline_row(
    ctx: &mut RenderCtx<'_>,
    nodes: &[Node],
    base_style: InlineStyle,
    line_height_mult: f32,
) -> AnyElement {
    let mut blocks: Vec<AnyElement> = Vec::new();
    let mut flow_items: Vec<FlowItem> = Vec::new();
    let mut pending = InlineFlow::new();

    for node in nodes {
        collect_inline_items(
            ctx,
            node,
            base_style,
            &mut pending,
            &mut flow_items,
            &mut blocks,
        );
    }
    flush_pending_to_flow(ctx, base_style.size, &mut pending, &mut flow_items);
    flush_flow_element(
        ctx,
        base_style.size,
        line_height_mult,
        &mut flow_items,
        &mut blocks,
    );

    if blocks.is_empty() {
        return div().into_any_element();
    }
    if blocks.len() == 1 {
        return blocks.pop().unwrap();
    }
    div()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(6.0 * ctx.zoom))
        .w_full()
        .children(blocks)
        .into_any_element()
}

fn flush_pending_to_flow(
    ctx: &mut RenderCtx<'_>,
    font_size: f32,
    pending: &mut InlineFlow,
    flow_items: &mut Vec<FlowItem>,
) {
    if pending.is_empty() {
        return;
    }
    let seg_ix = ctx.seg_ix;
    ctx.seg_ix += 1;
    let text = std::mem::take(&mut pending.text);
    let runs = std::mem::take(&mut pending.runs);
    let links = std::mem::take(&mut pending.link_ranges);
    let runs = decorate_runs(
        &text,
        runs,
        ctx.search,
        ctx.theme.search_match_bg,
        ctx.selection
            .selected_byte_range(ctx.section_ix, seg_ix, text.len()),
        ctx.theme.selection_bg,
    );
    flow_items.push(FlowItem::Text {
        seg_ix,
        text,
        runs,
        links,
        font_size: px(font_size),
    });
}

fn flush_flow_element(
    ctx: &mut RenderCtx<'_>,
    font_size: f32,
    line_height_mult: f32,
    flow_items: &mut Vec<FlowItem>,
    blocks: &mut Vec<AnyElement>,
) {
    if flow_items.is_empty() {
        return;
    }
    let items = Rc::new(std::mem::take(flow_items));
    let el = InlineFlowElement {
        section_ix: ctx.section_ix,
        items,
        base_line_height: px(font_size * line_height_mult),
        fallback_max_width: px(ctx.max_width.max(40.0)),
        selection_bg: ctx.theme.selection_bg,
        registry: ctx.registry.clone(),
        on_event: ctx.on_event.clone(),
        layout_cache: Rc::new(RefCell::new(None)),
        click_down: Rc::new(RefCell::new(None)),
    };
    blocks.push(div().w_full().child(el).into_any_element());
}

fn collect_inline_items(
    ctx: &mut RenderCtx<'_>,
    node: &Node,
    style: InlineStyle,
    pending: &mut InlineFlow,
    flow_items: &mut Vec<FlowItem>,
    blocks: &mut Vec<AnyElement>,
) {
    match node {
        Node::Group(Tag::Image { dest_url, .. }, children) => {
            flush_pending_to_flow(ctx, style.size, pending, flow_items);
            flush_flow_element(ctx, style.size, ctx.theme.line_height, flow_items, blocks);
            let mut alt = String::new();
            for child in children {
                child.append_text(&mut alt);
            }
            blocks.push(render_picture(ctx, dest_url, &alt));
        }
        Node::Group(Tag::Link { dest_url, .. }, children) => {
            if children
                .iter()
                .any(|c| matches!(c, Node::Group(Tag::Image { .. }, _)))
            {
                for c in children {
                    collect_inline_items(ctx, c, style, pending, flow_items, blocks);
                }
            } else {
                let mut label = String::new();
                for c in children {
                    c.append_text(&mut label);
                }
                let font = body_font(ctx.theme, style.bold, style.italic);
                pending.push(
                    &label,
                    font,
                    ctx.theme.accent,
                    None,
                    style.strike,
                    Some(dest_url),
                );
            }
        }
        Node::Group(tag, children) => {
            let next = InlineStyle {
                bold: style.bold || matches!(tag, Tag::Strong),
                italic: style.italic || matches!(tag, Tag::Emphasis),
                strike: style.strike || matches!(tag, Tag::Strikethrough),
                ..style
            };
            for c in children {
                collect_inline_items(ctx, c, next, pending, flow_items, blocks);
            }
        }
        Node::Leaf(Event::Text(text)) => {
            let font = body_font(ctx.theme, style.bold, style.italic);
            let color = style.color.unwrap_or(if style.bold {
                ctx.theme.strong
            } else {
                ctx.theme.text
            });
            pending.push(text, font, color, None, style.strike, None);
        }
        Node::Leaf(Event::Code(text)) => {
            let font = mono_font(ctx.theme, style.bold, style.italic);
            pending.push(
                text,
                font,
                ctx.theme.code_text,
                Some(ctx.theme.code_bg),
                style.strike,
                None,
            );
        }
        Node::Leaf(Event::InlineMath(tex)) => {
            flush_pending_to_flow(ctx, style.size, pending, flow_items);
            let seg_ix = ctx.seg_ix;
            ctx.seg_ix += 1;
            let color = style.color.unwrap_or(if style.bold {
                ctx.theme.strong
            } else {
                ctx.theme.text
            });
            let selected = ctx.selection.is_segment_selected(ctx.section_ix, seg_ix);
            if let Some(formula) = ctx.math.get(tex, false).cloned() {
                let mut h = DefaultHasher::new();
                formula.bytes.hash(&mut h);
                let svg_key = SharedString::from(format!("__math_svg__{}", h.finish()));
                flow_items.push(FlowItem::Formula {
                    seg_ix,
                    tex: tex.to_string(),
                    svg_key,
                    bytes: formula.bytes,
                    width: px(formula.width_em * style.size),
                    height: px(formula.height_em * style.size),
                    color,
                    selected,
                });
            } else {
                let font = mono_font(ctx.theme, false, false);
                pending.push(
                    &format!("${tex}$"),
                    font,
                    ctx.theme.muted,
                    selected.then_some(ctx.theme.selection_bg),
                    false,
                    None,
                );
                // Keep seg_ix alignment when falling back to text
                ctx.seg_ix = seg_ix;
                flush_pending_to_flow(ctx, style.size, pending, flow_items);
            }
        }
        Node::Leaf(Event::DisplayMath(tex)) => {
            flush_pending_to_flow(ctx, style.size, pending, flow_items);
            flush_flow_element(ctx, style.size, ctx.theme.line_height, flow_items, blocks);
            let seg_ix = ctx.seg_ix;
            ctx.seg_ix += 1;
            let color = style.color.unwrap_or(if style.bold {
                ctx.theme.strong
            } else {
                ctx.theme.text
            });
            let selected = ctx.selection.is_segment_selected(ctx.section_ix, seg_ix);
            blocks.push(render_display_formula(
                ctx,
                seg_ix,
                tex,
                style.size,
                color,
                selected,
            ));
        }
        Node::Leaf(Event::InlineHtml(html) | Event::Html(html)) => {
            if let Some(caps) = HTML_IMAGE.captures(html) {
                flush_pending_to_flow(ctx, style.size, pending, flow_items);
                flush_flow_element(ctx, style.size, ctx.theme.line_height, flow_items, blocks);
                let src = caps.get(1).or_else(|| caps.get(2)).unwrap().as_str();
                blocks.push(render_picture(ctx, src, ""));
            } else {
                let font = mono_font(ctx.theme, false, false);
                pending.push(html, font, ctx.theme.muted, None, false, None);
            }
        }
        Node::Leaf(Event::SoftBreak) => {
            let font = body_font(ctx.theme, style.bold, style.italic);
            let color = style.color.unwrap_or(ctx.theme.text);
            pending.push(" ", font, color, None, false, None);
        }
        Node::Leaf(Event::HardBreak) => {
            let font = body_font(ctx.theme, style.bold, style.italic);
            let color = style.color.unwrap_or(ctx.theme.text);
            pending.push("\n", font, color, None, false, None);
        }
        Node::Leaf(Event::TaskListMarker(done)) => {
            let font = body_font(ctx.theme, true, false);
            pending.push(
                if *done { "[✓]  " } else { "[ ]  " },
                font,
                ctx.theme.accent,
                None,
                false,
                None,
            );
        }
        Node::Leaf(Event::FootnoteReference(label)) => {
            let font = body_font(ctx.theme, false, false);
            pending.push(
                &format!("[{label}]"),
                font,
                ctx.theme.accent,
                None,
                false,
                None,
            );
        }
        _ => {}
    }
}

fn render_display_formula(
    ctx: &mut RenderCtx<'_>,
    seg_ix: usize,
    tex: &str,
    size: f32,
    color: Hsla,
    selected: bool,
) -> AnyElement {
    let formula_opt = ctx.math.get(tex, true).cloned();
    let tex_owned = tex.to_owned();
    let on_event = ctx.on_event.clone();
    let sel_bg = ctx.theme.selection_bg;
    let content = if let Some(formula) = formula_opt {
        let raw_w = formula.width_em * size;
        let raw_h = formula.height_em * size;
        let max_w = ctx.max_width.max(40.0);
        let scale = (max_w / raw_w.max(1.0)).min(1.0);
        let w = px(raw_w * scale);
        let h = px(raw_h * scale);
        let svg_el = svg().data(&formula.bytes).w(w).h(h).text_color(color);
        let inner = div()
            .id(ElementId::Name(SharedString::from(format!(
                "math-{}-{}",
                ctx.section_ix, seg_ix
            ))))
            .px(px(2.0))
            .rounded_sm()
            .when(selected, |d| d.bg(sel_bg))
            .on_mouse_down(MouseButton::Right, move |ev, window, cx| {
                cx.stop_propagation();
                on_event(
                    ReaderEvent::FormulaContextMenu(tex_owned.clone(), ev.position),
                    window,
                    cx,
                );
            })
            .child(svg_el);
        div()
            .w_full()
            .flex()
            .justify_center()
            .py(px(6.0 * ctx.zoom))
            .child(inner)
            .into_any_element()
    } else {
        div()
            .font(mono_font(ctx.theme, false, false))
            .text_size(px(size))
            .text_color(ctx.theme.muted)
            .when(selected, |d| d.bg(sel_bg))
            .child(format!("$${tex}$$"))
            .into_any_element()
    };

    HitRecorder {
        section_ix: ctx.section_ix,
        seg_ix,
        registry: ctx.registry.clone(),
        child: content,
    }
    .into_any_element()
}

fn render_mermaid_block(ctx: &mut RenderCtx<'_>, code: &str) -> AnyElement {
    let code_hash = mermaid::hash_source(code);
    let show_source = ctx.mermaid_show_source.contains(&code_hash);
    let rendered = ctx.mermaid.get_or_render(code, ctx.theme);
    let on_ev_chart = ctx.on_event.clone();
    let on_ev_src = ctx.on_event.clone();
    let active_bg = ctx.theme.active_bg;
    let hover_bg = ctx.theme.hover_bg;
    let accent = ctx.theme.accent;
    let muted = ctx.theme.muted;

    let pill = |id: String, label: &'static str, active: bool| {
        div()
            .id(ElementId::Name(SharedString::from(id)))
            .px(px(8.0 * ctx.zoom))
            .py(px(2.0 * ctx.zoom))
            .rounded(px(4.0))
            .text_size(px(11.5 * ctx.zoom))
            .cursor(CursorStyle::PointingHand)
            .bg(if active {
                active_bg
            } else {
                gpui::transparent_black()
            })
            .text_color(if active { accent } else { muted })
            .hover(move |s| s.bg(hover_bg))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(label)
    };

    let showing_diagram = !show_source && rendered.is_ok();
    let header = div()
        .w_full()
        .px(px(12.0 * ctx.zoom))
        .py(px(6.0 * ctx.zoom))
        .bg(ctx.theme.code_bg)
        .border_b_1()
        .border_color(ctx.theme.line)
        .flex()
        .flex_row()
        .justify_between()
        .items_center()
        .child(
            div()
                .text_size(px(12.0 * ctx.zoom))
                .font(mono_font(ctx.theme, false, false))
                .text_color(ctx.theme.muted)
                .child("mermaid"),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(4.0))
                .child(
                    pill(
                        format!("mmd-chart-{}-{}", ctx.section_ix, code_hash),
                        "图表",
                        showing_diagram,
                    )
                    .on_click(move |_, window, cx| {
                        if !showing_diagram {
                            on_ev_chart(ReaderEvent::ToggleMermaidSource(code_hash), window, cx);
                        }
                    }),
                )
                .child(
                    pill(
                        format!("mmd-src-{}-{}", ctx.section_ix, code_hash),
                        "源码",
                        !showing_diagram,
                    )
                    .on_click(move |_, window, cx| {
                        if showing_diagram {
                            on_ev_src(ReaderEvent::ToggleMermaidSource(code_hash), window, cx);
                        }
                    }),
                ),
        );

    let body: AnyElement = match rendered {
        Ok(diagram) if !show_source => {
            let seg_ix = ctx.seg_ix;
            if !code.is_empty() {
                ctx.seg_ix += 1;
            }
            let selected = !code.is_empty()
                && ctx.selection.is_segment_selected(ctx.section_ix, seg_ix);
            let max_w = (ctx.max_width - 28.0 * ctx.zoom).max(120.0);
            let max_h = 520.0 * ctx.zoom;
            let scale = (max_w / diagram.natural_size.0.max(1.0))
                .min(max_h / diagram.natural_size.1.max(1.0))
                .min(ctx.zoom);
            let w = px((diagram.natural_size.0 * scale).max(24.0));
            let h = px((diagram.natural_size.1 * scale).max(24.0));
            let img_click = diagram.image.clone();
            let bytes_click = diagram.svg_bytes.clone();
            let src_click = code.to_owned();
            let nat = diagram.natural_size;
            let ev_click = ctx.on_event.clone();
            let img_menu = diagram.image.clone();
            let bytes_menu = diagram.svg_bytes.clone();
            let src_menu = code.to_owned();
            let ev_menu = ctx.on_event.clone();
            let sel_bg = ctx.theme.selection_bg;

            let inner = div()
                .w_full()
                .p(px(14.0 * ctx.zoom))
                .flex()
                .justify_center()
                .items_center()
                .when(selected, |d| d.bg(sel_bg))
                .child(
                    div()
                        .id(ElementId::Name(SharedString::from(format!(
                            "mmd-img-{}-{}",
                            ctx.section_ix, code_hash
                        ))))
                        .flex_shrink_0()
                        .cursor(CursorStyle::PointingHand)
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(move |_, window, cx| {
                            ev_click(
                                ReaderEvent::PreviewMermaid {
                                    image: img_click.clone(),
                                    svg_bytes: bytes_click.clone(),
                                    source: src_click.clone(),
                                    natural_size: nat,
                                },
                                window,
                                cx,
                            );
                        })
                        .on_mouse_down(MouseButton::Right, move |ev, window, cx| {
                            cx.stop_propagation();
                            ev_menu(
                                ReaderEvent::MermaidContextMenu {
                                    image: img_menu.clone(),
                                    svg_bytes: bytes_menu.clone(),
                                    source: src_menu.clone(),
                                    natural_size: nat,
                                    position: ev.position,
                                },
                                window,
                                cx,
                            );
                        })
                        .child(img(diagram.image).w(w).h(h)),
                )
                .into_any_element();

            if !code.is_empty() {
                HitRecorder {
                    section_ix: ctx.section_ix,
                    seg_ix,
                    registry: ctx.registry.clone(),
                    child: inner,
                }
                .into_any_element()
            } else {
                inner
            }
        }
        res => {
            let err_note = res.err();
            let code_size = ctx.theme.code_size * ctx.zoom;
            let code_lh = code_size * 1.5;
            let mut wrap = div()
                .w_full()
                .bg(ctx.theme.code_bg)
                .px(px(14.0 * ctx.zoom))
                .py(px(11.0 * ctx.zoom))
                .flex()
                .flex_col()
                .gap(px(6.0 * ctx.zoom));
            if let Some(err) = err_note {
                wrap = wrap.child(
                    div()
                        .text_size(px(12.0 * ctx.zoom))
                        .text_color(ctx.theme.danger)
                        .child(SharedString::from(format!(
                            "Mermaid 渲染失败，已回退源码：{err}"
                        ))),
                );
            }
            if !code.is_empty() {
                let seg_ix = ctx.seg_ix;
                ctx.seg_ix += 1;
                let font = mono_font(ctx.theme, false, false);
                let runs = vec![TextRun {
                    len: code.len(),
                    font,
                    color: ctx.theme.text,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                }];
                let runs = decorate_runs(
                    code,
                    runs,
                    ctx.search,
                    ctx.theme.search_match_bg,
                    ctx.selection
                        .selected_byte_range(ctx.section_ix, seg_ix, code.len()),
                    ctx.theme.selection_bg,
                );
                let styled =
                    StyledText::new(SharedString::from(code.to_owned())).with_runs(runs);
                let layout = styled.layout().clone();
                wrap = wrap.child(TextHitRecorder {
                    section_ix: ctx.section_ix,
                    seg_ix,
                    layout,
                    text_len: code.len(),
                    registry: ctx.registry.clone(),
                    child: div()
                        .w_full()
                        .text_size(px(code_size))
                        .line_height(px(code_lh))
                        .font(mono_font(ctx.theme, false, false))
                        .child(styled)
                        .into_any_element(),
                });
            }
            wrap.into_any_element()
        }
    };

    div()
        .w_full()
        .bg(ctx.theme.paper_bg)
        .border_1()
        .border_color(ctx.theme.line)
        .rounded_md()
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(header)
        .child(body)
        .into_any_element()
}

fn render_picture(ctx: &mut RenderCtx<'_>, dest: &str, alt: &str) -> AnyElement {
    let Some(picture) = Picture::new(ctx.doc_path, dest, alt) else {
        if dest.starts_with("https://") || dest.starts_with("http://") {
            let url = dest.to_owned();
            let ev = ctx.on_event.clone();
            let label = if alt.is_empty() {
                "查看网络图片"
            } else {
                alt
            };
            return div()
                .id(ElementId::Name(SharedString::from(format!(
                    "ext-img-{}-{}",
                    ctx.section_ix, ctx.seg_ix
                ))))
                .text_color(ctx.theme.accent)
                .cursor(CursorStyle::PointingHand)
                .on_click(move |_, window, cx| {
                    ev(ReaderEvent::OpenExternal(url.clone()), window, cx);
                })
                .child(label.to_owned())
                .into_any_element();
        }
        return div()
            .text_color(ctx.theme.muted)
            .child(format!("[图片：{alt}]"))
            .into_any_element();
    };

    let nat = crate::media::probe_image_size(&picture.path).unwrap_or((480.0, 320.0));
    let max_w = (ctx.max_width - 12.0).max(80.0);
    let max_h = 450.0 * ctx.zoom;
    let scale = (max_w / nat.0.max(1.0))
        .min(max_h / nat.1.max(1.0))
        .min(ctx.zoom);
    let w = px((nat.0 * scale).max(16.0));
    let h = px((nat.1 * scale).max(16.0));
    let pic_click = picture.clone();
    let pic_menu = picture.clone();
    let ev_click = ctx.on_event.clone();
    let ev_menu = ctx.on_event.clone();

    div()
        .flex()
        .flex_row()
        .child(
            div()
                .id(ElementId::Name(SharedString::from(format!(
                    "img-{}-{}",
                    ctx.section_ix,
                    picture.path.display()
                ))))
                .flex_shrink_0()
                .p(px(3.0))
                .rounded_md()
                .border_1()
                .border_color(ctx.theme.line)
                .cursor(CursorStyle::PointingHand)
                .on_click(move |_, window, cx| {
                    ev_click(ReaderEvent::PreviewPicture(pic_click.clone()), window, cx);
                })
                .on_mouse_down(MouseButton::Right, move |ev, window, cx| {
                    cx.stop_propagation();
                    ev_menu(
                        ReaderEvent::PictureContextMenu(pic_menu.clone(), ev.position),
                        window,
                        cx,
                    );
                })
                .child(img(picture.path).w(w).h(h)),
        )
        .into_any_element()
}

fn render_table(ctx: &mut RenderCtx<'_>, columns: usize, rows: &[Node]) -> AnyElement {
    if columns == 0 {
        return div().into_any_element();
    }
    let size = ctx.theme.body_size * ctx.zoom;
    let pad_x = if ctx.max_width >= 95.0 * columns as f32 {
        9.0
    } else {
        6.0
    };
    let pad_y = 7.0;
    let margins = pad_x * 2.0;

    let mut minimum = vec![0.0_f32; columns];
    let mut preferred = vec![0.0_f32; columns];
    for row in rows {
        let Node::Group(Tag::TableHead | Tag::TableRow, cells) = row else {
            continue;
        };
        for (col, cell) in cells.iter().take(columns).enumerate() {
            let mut text = String::new();
            cell.append_text(&mut text);
            let approx_text_w = text.chars().fold(0.0_f32, |acc, ch| {
                acc + if ch.is_ascii() {
                    size * 0.56
                } else {
                    size * 1.02
                }
            });
            let formula_w = widest_formula(cell, ctx.math, size);
            minimum[col] = minimum[col].max(formula_w + margins + 6.0);
            preferred[col] = preferred[col].max((approx_text_w + margins).min(340.0 * ctx.zoom));
        }
    }
    for (min, pref) in minimum.iter_mut().zip(&preferred) {
        *min = min.max(pref.min(64.0 * ctx.zoom).max(margins + 14.0));
    }
    let min_sum: f32 = minimum.iter().sum();
    let extra = (ctx.max_width.floor() - min_sum - (columns + 1) as f32).max(0.0);
    let weights: Vec<f32> = preferred
        .iter()
        .zip(&minimum)
        .map(|(p, m)| (p - m).max(8.0))
        .collect();
    let total_w: f32 = weights.iter().sum();
    let widths: Vec<f32> = minimum
        .iter()
        .zip(weights)
        .map(|(m, w)| (m + extra * w / total_w).ceil())
        .collect();
    let table_w: f32 = widths.iter().sum();

    let border = ctx.theme.table_border;
    let mut table = div()
        .flex()
        .flex_col()
        .w(px(table_w))
        .border_1()
        .border_color(border);

    let mut first_row = true;
    for row in rows {
        let Node::Group(Tag::TableHead | Tag::TableRow, cells) = row else {
            continue;
        };
        if !first_row {
            ctx.seg_ix += 1;
        }
        let header = matches!(row, Node::Group(Tag::TableHead, _));
        let mut row_div = div().flex().flex_row().items_stretch().w_full();
        if !first_row {
            row_div = row_div.border_t_1().border_color(border);
        }
        first_row = false;

        for (col, &col_w) in widths.iter().enumerate() {
            if col > 0 {
                ctx.seg_ix += 1;
            }
            let cell_inner = if let Some(Node::Group(_, content)) = cells.get(col) {
                let prev_max = ctx.max_width;
                ctx.max_width = (col_w - margins - 2.0).max(24.0);
                let style = InlineStyle {
                    bold: header,
                    italic: false,
                    strike: false,
                    size,
                    color: header.then_some(ctx.theme.strong),
                };
                let rendered = render_inline_row(ctx, content, style, ctx.theme.line_height);
                ctx.max_width = prev_max;
                rendered
            } else {
                div().into_any_element()
            };
            let mut cell_div = div()
                .w(px(col_w))
                .flex_shrink_0()
                .px(px(pad_x))
                .py(px(pad_y))
                .child(cell_inner);
            if col > 0 {
                cell_div = cell_div.border_l_1().border_color(border);
            }
            row_div = row_div.child(cell_div);
        }
        table = table.child(row_div);
    }

    div()
        .id(ElementId::Name(SharedString::from(format!(
            "table-scroll-{}",
            ctx.section_ix
        ))))
        .w_full()
        .overflow_x_scroll()
        .child(table)
        .into_any_element()
}

fn widest_formula(node: &Node, math: &mut MathCache, size: f32) -> f32 {
    match node {
        Node::Group(_, children) => children
            .iter()
            .map(|c| widest_formula(c, math, size))
            .fold(0.0, f32::max),
        Node::Leaf(Event::InlineMath(tex) | Event::DisplayMath(tex)) => {
            let display = matches!(node, Node::Leaf(Event::DisplayMath(_)));
            math.width(tex, display, size).unwrap_or_default()
        }
        _ => 0.0,
    }
}

fn body_font(theme: &ResolvedTheme, bold: bool, italic: bool) -> Font {
    theme.body_font_spec(
        if bold {
            FontWeight::BOLD
        } else {
            FontWeight::NORMAL
        },
        if italic {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        },
    )
}

fn mono_font(theme: &ResolvedTheme, bold: bool, italic: bool) -> Font {
    theme.mono_font_spec(
        if bold {
            FontWeight::BOLD
        } else {
            FontWeight::NORMAL
        },
        if italic {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        },
    )
}

#[cfg(test)]
fn make_font(family: &SharedString, bold: bool, italic: bool) -> Font {
    let mut font = gpui::font(family.clone());
    font.weight = if bold {
        FontWeight::BOLD
    } else {
        FontWeight::NORMAL
    };
    font.style = if italic {
        FontStyle::Italic
    } else {
        FontStyle::Normal
    };
    font
}

fn decorate_runs(
    text: &str,
    mut runs: Vec<TextRun>,
    search: Option<&Regex>,
    search_bg: Hsla,
    selection: Option<Range<usize>>,
    selection_bg: Hsla,
) -> Vec<TextRun> {
    if let Some(re) = search {
        for mat in re.find_iter(text) {
            runs = paint_bg_range(runs, mat.start()..mat.end(), search_bg);
        }
    }
    if let Some(sel) = selection {
        runs = paint_bg_range(runs, sel, selection_bg);
    }
    runs
}

fn paint_bg_range(runs: Vec<TextRun>, range: Range<usize>, bg: Hsla) -> Vec<TextRun> {
    if range.is_empty() {
        return runs;
    }
    let mut out = Vec::with_capacity(runs.len() + 2);
    let mut cursor = 0usize;
    for run in runs {
        let end = cursor + run.len;
        if end <= range.start || cursor >= range.end {
            out.push(run);
        } else {
            let a = range.start.max(cursor);
            let b = range.end.min(end);
            if a > cursor {
                out.push(TextRun {
                    len: a - cursor,
                    ..run.clone()
                });
            }
            out.push(TextRun {
                len: b - a,
                background_color: Some(bg),
                ..run.clone()
            });
            if end > b {
                out.push(TextRun {
                    len: end - b,
                    ..run
                });
            }
        }
        cursor = end;
    }
    out
}

pub fn ensure_selection_segments_aligned_helper() -> bool {
    let _ = selection::is_img_html("<img src=\"a.png\">");
    true
}

static HTML_IMAGE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
    Regex::new(r#"(?is)^\s*<img\b[^>]*?\s+src\s*=\s*(?:"([^"]+)"|'([^']+)')[^>]*>\s*$"#)
        .expect("valid image pattern")
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slice_runs_preserves_multibyte_utf8_boundaries() {
        let s = "异网格（n = 48，匹配五区平均逆协方差）";
        let f_norm = make_font(&SharedString::from("Segoe UI"), false, false);
        let f_bold = make_font(&SharedString::from("Segoe UI"), true, false);
        let prefix = "异网格（";
        let runs = vec![
            TextRun {
                len: prefix.len(),
                font: f_bold,
                color: gpui::black(),
                background_color: None,
                underline: None,
                strikethrough: None,
            },
            TextRun {
                len: s.len() - prefix.len(),
                font: f_norm,
                color: gpui::black(),
                background_color: None,
                underline: None,
                strikethrough: None,
            },
        ];
        let a = "异".len();
        let b = s.find('，').unwrap();
        let sliced = slice_runs(&runs, a..b);
        let total: usize = sliced.iter().map(|r| r.len).sum();
        assert_eq!(total, b - a);
        assert_eq!(sliced.len(), 2);
        assert_eq!(sliced[0].font.weight, FontWeight::BOLD);
        assert_eq!(sliced[1].font.weight, FontWeight::NORMAL);
    }
}
