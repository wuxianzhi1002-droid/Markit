use crate::document::{Node, Section};
use gpui::{Bounds, Pixels, Point, ShapedLine, TextLayout};
use pulldown_cmark::{Event, Tag};
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SelectSegment {
    Text(String),
    InlineMath(String),
    DisplayMath(String),
    LineBreak,
    Tab,
}

impl SelectSegment {
    pub fn copy_text(&self) -> String {
        match self {
            Self::Text(s) => s.clone(),
            Self::InlineMath(tex) => format!("${tex}$"),
            Self::DisplayMath(tex) => format!("$${tex}$$"),
            Self::LineBreak => "\n".to_owned(),
            Self::Tab => "\t".to_owned(),
        }
    }

    pub fn byte_len(&self) -> usize {
        match self {
            Self::Text(s) => s.len(),
            Self::InlineMath(_) | Self::DisplayMath(_) | Self::LineBreak | Self::Tab => 1,
        }
    }
}

pub fn segments_for_section(section: &Section) -> Vec<SelectSegment> {
    let mut out = Vec::new();
    let mut pending = String::new();
    collect_block(&section.node, &mut pending, &mut out);
    flush_pending(&mut pending, &mut out);
    out
}

fn flush_pending(pending: &mut String, out: &mut Vec<SelectSegment>) {
    if !pending.is_empty() {
        out.push(SelectSegment::Text(std::mem::take(pending)));
    }
}

fn collect_block(node: &Node, pending: &mut String, out: &mut Vec<SelectSegment>) {
    match node {
        Node::Group(Tag::Heading { .. } | Tag::Paragraph, children) => {
            collect_inlines(children, pending, out);
        }
        Node::Group(Tag::BlockQuote(_), children) => {
            for (i, child) in children.iter().enumerate() {
                if i > 0 {
                    flush_pending(pending, out);
                    out.push(SelectSegment::LineBreak);
                }
                collect_block(child, pending, out);
            }
        }
        Node::Group(Tag::List(_), items) => {
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    flush_pending(pending, out);
                    out.push(SelectSegment::LineBreak);
                }
                collect_block(item, pending, out);
            }
        }
        Node::Group(Tag::Item, children) => {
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
                    flush_pending(pending, out);
                    out.push(SelectSegment::LineBreak);
                }
                first = false;
                if end > 0 {
                    collect_inlines(&children[start..start + end], pending, out);
                    start += end;
                } else {
                    collect_block(&children[start], pending, out);
                    start += 1;
                }
            }
        }
        Node::Group(Tag::CodeBlock(_), children) => {
            let mut text = String::new();
            for child in children {
                child.append_text(&mut text);
            }
            let trimmed = text.trim_end_matches('\n');
            if !trimmed.is_empty() {
                pending.push_str(trimmed);
            }
        }
        Node::Group(Tag::Table(_), rows) => {
            let mut first_row = true;
            for row in rows {
                let Node::Group(Tag::TableHead | Tag::TableRow, cells) = row else {
                    continue;
                };
                if !first_row {
                    flush_pending(pending, out);
                    out.push(SelectSegment::LineBreak);
                }
                first_row = false;
                for (c_ix, cell) in cells.iter().enumerate() {
                    if c_ix > 0 {
                        flush_pending(pending, out);
                        out.push(SelectSegment::Tab);
                    }
                    if let Node::Group(_, content) = cell {
                        collect_inlines(content, pending, out);
                    }
                }
            }
        }
        Node::Group(Tag::FootnoteDefinition(_label), children) => {
            for (i, child) in children.iter().enumerate() {
                if i > 0 {
                    flush_pending(pending, out);
                    out.push(SelectSegment::LineBreak);
                }
                collect_block(child, pending, out);
            }
        }
        Node::Group(_, children) => {
            collect_inlines(children, pending, out);
        }
        Node::Leaf(Event::Rule) => {}
        _ => collect_inlines(std::slice::from_ref(node), pending, out),
    }
}

fn collect_inlines(nodes: &[Node], pending: &mut String, out: &mut Vec<SelectSegment>) {
    for node in nodes {
        match node {
            Node::Group(Tag::Image { .. }, _) => {}
            Node::Group(Tag::Link { .. }, children) => {
                if children
                    .iter()
                    .any(|c| matches!(c, Node::Group(Tag::Image { .. }, _)))
                {
                    collect_inlines(children, pending, out);
                } else {
                    for c in children {
                        c.append_text(pending);
                    }
                }
            }
            Node::Group(_, children) => {
                collect_inlines(children, pending, out);
            }
            Node::Leaf(Event::Text(text) | Event::Code(text)) => pending.push_str(text),
            Node::Leaf(Event::InlineMath(tex)) => {
                flush_pending(pending, out);
                out.push(SelectSegment::InlineMath(tex.to_string()));
            }
            Node::Leaf(Event::DisplayMath(tex)) => {
                flush_pending(pending, out);
                out.push(SelectSegment::DisplayMath(tex.to_string()));
            }
            Node::Leaf(Event::InlineHtml(html) | Event::Html(html)) => {
                if !is_img_html(html) {
                    pending.push_str(html);
                }
            }
            Node::Leaf(Event::SoftBreak) => pending.push(' '),
            Node::Leaf(Event::HardBreak) => pending.push('\n'),
            Node::Leaf(Event::TaskListMarker(done)) => {
                pending.push_str(if *done { "[✓]  " } else { "[ ]  " });
            }
            Node::Leaf(Event::FootnoteReference(label)) => {
                pending.push_str(&format!("[{label}]"));
            }
            _ => {}
        }
    }
}

pub fn is_img_html(html: &str) -> bool {
    let lower = html.trim().to_ascii_lowercase();
    lower.starts_with("<img") && lower.ends_with('>') && lower.contains("src=")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DocPoint {
    pub section_ix: usize,
    pub segment_ix: usize,
    pub byte_offset: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DocSelection {
    pub anchor: Option<DocPoint>,
    pub focus: Option<DocPoint>,
    pub dragging: bool,
}

impl DocSelection {
    pub fn ordered(&self) -> Option<(DocPoint, DocPoint)> {
        let a = self.anchor?;
        let b = self.focus?;
        if a <= b { Some((a, b)) } else { Some((b, a)) }
    }

    pub fn is_empty(&self) -> bool {
        match self.ordered() {
            Some((a, b)) => a == b,
            None => true,
        }
    }

    pub fn clear(&mut self) {
        self.anchor = None;
        self.focus = None;
        self.dragging = false;
    }

    pub fn selected_byte_range(
        &self,
        section_ix: usize,
        segment_ix: usize,
        text_len: usize,
    ) -> Option<Range<usize>> {
        let (start, end) = self.ordered()?;
        if start == end {
            return None;
        }
        let here_start = DocPoint {
            section_ix,
            segment_ix,
            byte_offset: 0,
        };
        let here_end = DocPoint {
            section_ix,
            segment_ix,
            byte_offset: text_len,
        };
        if end <= here_start || start >= here_end {
            return None;
        }
        let from = if start.section_ix == section_ix && start.segment_ix == segment_ix {
            start.byte_offset.min(text_len)
        } else {
            0
        };
        let to = if end.section_ix == section_ix && end.segment_ix == segment_ix {
            end.byte_offset.min(text_len)
        } else {
            text_len
        };
        (from < to).then_some(from..to)
    }

    pub fn is_segment_selected(&self, section_ix: usize, segment_ix: usize) -> bool {
        self.selected_byte_range(section_ix, segment_ix, 1)
            .is_some()
    }

    pub fn extract_text(&self, sections: &[Section]) -> String {
        let Some((start, end)) = self.ordered() else {
            return String::new();
        };
        if start == end || sections.is_empty() {
            return String::new();
        }
        let first_sec = start.section_ix.min(sections.len() - 1);
        let last_sec = end.section_ix.min(sections.len() - 1);
        let mut output = String::new();

        for sec_ix in first_sec..=last_sec {
            if sec_ix > first_sec && !output.is_empty() && !output.ends_with('\n') {
                output.push('\n');
            }
            let segments = segments_for_section(&sections[sec_ix]);
            for (seg_ix, seg) in segments.iter().enumerate() {
                let len = seg.byte_len();
                let Some(range) = self.selected_byte_range(sec_ix, seg_ix, len) else {
                    continue;
                };
                match seg {
                    SelectSegment::Text(s) => {
                        let a = floor_char_boundary(s, range.start);
                        let b = ceil_char_boundary(s, range.end);
                        if a < b {
                            output.push_str(&s[a..b]);
                        }
                    }
                    other => {
                        output.push_str(&other.copy_text());
                    }
                }
            }
        }
        output
    }
}

fn floor_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = idx.min(s.len());
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn ceil_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = idx.min(s.len());
    while i < s.len() && !s.is_char_boundary(i) {
        i += 1;
    }
    i
}

#[derive(Clone)]
pub enum HitTarget {
    Text {
        layout: TextLayout,
        text_len: usize,
    },
    ShapedSlice {
        bounds: Bounds<Pixels>,
        line: ShapedLine,
        byte_offset_base: usize,
        text_len: usize,
    },
    Formula {
        bounds: Bounds<Pixels>,
    },
}

#[derive(Clone)]
struct HitEntry {
    section_ix: usize,
    segment_ix: usize,
    target: HitTarget,
}

/// Tracks screen geometry of visible selectable segments (text spans, wrapped inline slices, and formula SVGs).
#[derive(Default)]
pub struct HitRegistry {
    entries: Vec<HitEntry>,
    viewport_bounds: Option<Bounds<Pixels>>,
}

impl HitRegistry {
    pub fn begin_frame(&mut self, viewport: Bounds<Pixels>) {
        self.entries.clear();
        self.viewport_bounds = Some(viewport);
    }

    fn in_viewport(&self, bounds: Bounds<Pixels>) -> bool {
        match self.viewport_bounds {
            None => true,
            Some(vp) => bounds.bottom() >= vp.top() && bounds.top() <= vp.bottom(),
        }
    }

    pub fn clear_section(&mut self, section_ix: usize) {
        self.entries.retain(|e| e.section_ix != section_ix);
    }

    pub fn clear_all(&mut self) {
        self.entries.clear();
        self.viewport_bounds = None;
    }

    pub fn register_text(
        &mut self,
        section_ix: usize,
        segment_ix: usize,
        layout: TextLayout,
        text_len: usize,
    ) {
        if let Ok(bounds) =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| layout.bounds()))
            && !self.in_viewport(bounds)
        {
            return;
        }
        self.entries.push(HitEntry {
            section_ix,
            segment_ix,
            target: HitTarget::Text { layout, text_len },
        });
    }

    pub fn register_shaped_slice(
        &mut self,
        section_ix: usize,
        segment_ix: usize,
        bounds: Bounds<Pixels>,
        line: ShapedLine,
        byte_offset_base: usize,
        text_len: usize,
    ) {
        if !self.in_viewport(bounds) {
            return;
        }
        self.entries.push(HitEntry {
            section_ix,
            segment_ix,
            target: HitTarget::ShapedSlice {
                bounds,
                line,
                byte_offset_base,
                text_len,
            },
        });
    }

    pub fn register_formula(
        &mut self,
        section_ix: usize,
        segment_ix: usize,
        bounds: Bounds<Pixels>,
    ) {
        if !self.in_viewport(bounds) {
            return;
        }
        self.entries.push(HitEntry {
            section_ix,
            segment_ix,
            target: HitTarget::Formula { bounds },
        });
    }

    pub fn hit_test(&self, point: Point<Pixels>) -> Option<DocPoint> {
        // Pass 1: exact hit inside any visible target bounds.
        for entry in &self.entries {
            let section_ix = entry.section_ix;
            let segment_ix = entry.segment_ix;
            match &entry.target {
                HitTarget::Text { layout, text_len } => {
                    let bounds = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        layout.bounds()
                    })) {
                        Ok(b) => b,
                        Err(_) => continue,
                    };
                    if bounds.contains(&point) {
                        let byte_offset = match layout.index_for_position(point) {
                            Ok(ix) | Err(ix) => ix.min(*text_len),
                        };
                        return Some(DocPoint {
                            section_ix,
                            segment_ix,
                            byte_offset,
                        });
                    }
                }
                HitTarget::ShapedSlice {
                    bounds,
                    line,
                    byte_offset_base,
                    text_len,
                } => {
                    if bounds.contains(&point) {
                        let local = line.closest_index_for_x(point.x - bounds.left());
                        return Some(DocPoint {
                            section_ix,
                            segment_ix,
                            byte_offset: (byte_offset_base + local).min(*text_len),
                        });
                    }
                }
                HitTarget::Formula { bounds } => {
                    if bounds.contains(&point) {
                        let byte_offset = usize::from(point.x >= bounds.center().x);
                        return Some(DocPoint {
                            section_ix,
                            segment_ix,
                            byte_offset,
                        });
                    }
                }
            }
        }

        // Pass 2: nearest visible entry in blank space using lexicographic (dy, dx).
        let mut best: Option<(DocPoint, (f32, f32))> = None;
        for entry in &self.entries {
            let section_ix = entry.section_ix;
            let segment_ix = entry.segment_ix;
            let (bounds, candidate) = match &entry.target {
                HitTarget::Text { layout, text_len } => {
                    let bounds = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        layout.bounds()
                    })) {
                        Ok(b) => b,
                        Err(_) => continue,
                    };
                    let byte_offset = if point.y < bounds.top() {
                        0
                    } else if point.y > bounds.bottom() {
                        *text_len
                    } else {
                        let clamped = gpui::point(
                            point.x.clamp(bounds.left(), bounds.right()),
                            point.y,
                        );
                        match layout.index_for_position(clamped) {
                            Ok(ix) | Err(ix) => ix.min(*text_len),
                        }
                    };
                    (bounds, byte_offset)
                }
                HitTarget::ShapedSlice {
                    bounds,
                    line,
                    byte_offset_base,
                    text_len,
                } => {
                    let local = if point.x < bounds.left() {
                        0
                    } else if point.x > bounds.right() {
                        line.text.len()
                    } else {
                        line.closest_index_for_x(point.x - bounds.left())
                    };
                    (*bounds, (byte_offset_base + local).min(*text_len))
                }
                HitTarget::Formula { bounds } => {
                    let byte_offset = if point.y < bounds.top() {
                        0
                    } else if point.y > bounds.bottom() {
                        1
                    } else {
                        usize::from(point.x >= bounds.center().x)
                    };
                    (*bounds, byte_offset)
                }
            };
            let dist = rect_dist(bounds, point);
            if best.is_none_or(|(_, best_d)| is_closer(dist, best_d)) {
                best = Some((
                    DocPoint {
                        section_ix,
                        segment_ix,
                        byte_offset: candidate,
                    },
                    dist,
                ));
            }
        }
        best.map(|(p, _)| p)
    }
}

fn is_closer(cand: (f32, f32), best: (f32, f32)) -> bool {
    if (cand.0 - best.0).abs() > 0.5 {
        cand.0 < best.0
    } else {
        cand.1 < best.1
    }
}

fn rect_dist(bounds: Bounds<Pixels>, point: Point<Pixels>) -> (f32, f32) {
    let dy = if point.y < bounds.top() {
        f32::from(bounds.top() - point.y)
    } else if point.y > bounds.bottom() {
        f32::from(point.y - bounds.bottom())
    } else {
        0.0
    };
    let dx = if point.x < bounds.left() {
        f32::from(bounds.left() - point.x)
    } else if point.x > bounds.right() {
        f32::from(point.x - bounds.right())
    } else {
        0.0
    };
    (dy, dx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document;

    #[test]
    fn extracts_mixed_text_and_inline_formula_forward_and_backward() {
        let md = "前文 $a+b$ 中间 $\\mathrm{TiO_2}$ 后文";
        let sections = document::parse(md);
        let segs = segments_for_section(&sections[0]);
        assert_eq!(segs.len(), 5);
        assert_eq!(segs[0], SelectSegment::Text("前文 ".to_owned()));
        assert_eq!(segs[1], SelectSegment::InlineMath("a+b".to_owned()));
        assert_eq!(segs[2], SelectSegment::Text(" 中间 ".to_owned()));
        assert_eq!(
            segs[3],
            SelectSegment::InlineMath(r"\mathrm{TiO_2}".to_owned())
        );
        assert_eq!(segs[4], SelectSegment::Text(" 后文".to_owned()));

        let forward = DocSelection {
            anchor: Some(DocPoint {
                section_ix: 0,
                segment_ix: 0,
                byte_offset: 3,
            }),
            focus: Some(DocPoint {
                section_ix: 0,
                segment_ix: 4,
                byte_offset: 4,
            }),
            dragging: false,
        };
        assert_eq!(
            forward.extract_text(&sections),
            "文 $a+b$ 中间 $\\mathrm{TiO_2}$ 后"
        );

        let backward = DocSelection {
            anchor: forward.focus,
            focus: forward.anchor,
            dragging: false,
        };
        assert_eq!(
            backward.extract_text(&sections),
            forward.extract_text(&sections)
        );
    }

    #[test]
    fn extracts_across_display_math_and_table_rows() {
        let md = "标题段\n\n$$E = mc^2$$\n\n| A | B |\n| --- | --- |\n| $x^2$ | 值 |\n";
        let sections = document::parse(md);
        let sel = DocSelection {
            anchor: Some(DocPoint {
                section_ix: 0,
                segment_ix: 0,
                byte_offset: 0,
            }),
            focus: Some(DocPoint {
                section_ix: sections.len() - 1,
                segment_ix: 99,
                byte_offset: 99,
            }),
            dragging: false,
        };
        let copied = sel.extract_text(&sections);
        assert!(copied.contains("标题段"));
        assert!(copied.contains("$$E = mc^2$$"));
        assert!(copied.contains("$x^2$"));
        assert!(copied.contains("\t值"));
    }

    #[test]
    fn begin_frame_clears_stale_entries_and_prefers_same_row_over_lower_wider_section() {
        use gpui::{point, px, size};

        let mut reg = HitRegistry::default();
        // Register an old far-end formula sitting at the same coordinates from before scrolling.
        reg.register_formula(
            99,
            0,
            Bounds::new(point(px(100.0), px(100.0)), size(px(500.0), px(24.0))),
        );
        // Starting a new frame wipes stale off-screen entries and records the viewport.
        reg.begin_frame(Bounds::new(point(px(0.0), px(0.0)), size(px(1920.0), px(900.0))));
        // Row 1: short heading at x=100..220, y=100..124
        reg.register_formula(
            1,
            0,
            Bounds::new(point(px(100.0), px(100.0)), size(px(120.0), px(24.0))),
        );
        // Row 2: much wider paragraph only 5 px below at x=100..1600, y=129..153
        reg.register_formula(
            2,
            0,
            Bounds::new(point(px(100.0), px(129.0)), size(px(1500.0), px(24.0))),
        );
        // Off-screen section 120 must be ignored by in_viewport check.
        reg.register_formula(
            120,
            0,
            Bounds::new(point(px(100.0), px(1200.0)), size(px(800.0), px(24.0))),
        );

        // Far-right blank margin on row 1 (dx=1200, dy=0) must stay on section 1, not jump to section 2 (dy=5, dx=0)!
        let hit = reg.hit_test(point(px(1420.0), px(112.0))).unwrap();
        assert_eq!(hit.section_ix, 1);
        assert_eq!(hit.byte_offset, 1);
    }
}
