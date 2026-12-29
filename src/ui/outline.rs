use super::MarkItApp;
use gpui::{Context, CursorStyle, FontWeight, MouseButton, SharedString, div, list, prelude::*, px};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutlineTone {
    Strong,
    Text,
    Muted,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutlineItemStyle {
    pub font_size: f32,
    pub line_height: f32,
    pub weight: FontWeight,
    pub indent: f32,
    pub pad_top: f32,
    pub pad_bottom: f32,
    pub tone: OutlineTone,
}

pub fn outline_item_style(depth: usize, outline_width: f32) -> OutlineItemStyle {
    let (font_size, line_height, weight, pad_top, pad_bottom, tone) = match depth {
        0 => (15.0, 21.5, FontWeight::BOLD, 7.0, 5.0, OutlineTone::Strong),
        1 => (13.5, 19.5, FontWeight::SEMIBOLD, 5.5, 4.5, OutlineTone::Strong),
        2 => (12.5, 18.5, FontWeight::MEDIUM, 4.5, 4.0, OutlineTone::Text),
        3 => (11.8, 17.5, FontWeight::NORMAL, 3.5, 3.5, OutlineTone::Muted),
        4 => (11.2, 17.0, FontWeight::NORMAL, 3.0, 3.0, OutlineTone::Muted),
        _ => (10.8, 16.5, FontWeight::NORMAL, 3.0, 3.0, OutlineTone::Muted),
    };
    let max_indent = (outline_width * 0.42).max(18.0);
    let indent = (10.0 + depth as f32 * 10.0).min(max_indent);
    OutlineItemStyle {
        font_size,
        line_height,
        weight,
        indent,
        pad_top,
        pad_bottom,
        tone,
    }
}

pub fn render_outline(app: &MarkItApp, cx: &mut Context<MarkItApp>) -> impl IntoElement {
    let theme = &app.theme;
    let width = px(app.outline_width);
    let view = cx.entity();

    div()
        .id("markit-outline")
        .w(width)
        .h_full()
        .flex_shrink_0()
        .bg(theme.paper_bg)
        .border_r_1()
        .border_color(theme.panel_border)
        .flex()
        .flex_row()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .flex_col()
                .child(
                    div()
                        .px(px(14.0))
                        .pt(px(12.0))
                        .pb(px(8.0))
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.muted)
                        .child("目录"),
                )
                .child(if app.tab().outline.is_empty() {
                    div()
                        .px(px(14.0))
                        .py(px(8.0))
                        .text_size(px(12.5))
                        .text_color(theme.muted)
                        .child("暂无标题")
                        .into_any_element()
                } else {
                    div()
                        .id(gpui::ElementId::Name(SharedString::from(format!(
                            "outline-tab-{}",
                            app.tab().id
                        ))))
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .flex()
                        .flex_col()
                        .child(
                            list(app.tab().outline_list.clone(), move |ix, _window, cx| {
                                let Some((label, style, sec_ix, byte, text_color, hover_bg)) = ({
                                    let this = view.read(cx);
                                    this.tab().outline.get(ix).map(|entry| {
                                        let style =
                                            outline_item_style(entry.depth, this.outline_width);
                                        let text_color = match style.tone {
                                            OutlineTone::Strong => this.theme.strong,
                                            OutlineTone::Text => this.theme.text,
                                            OutlineTone::Muted => this.theme.muted,
                                        };
                                        (
                                            SharedString::from(entry.text.clone()),
                                            style,
                                            entry.section_ix,
                                            entry.source_start,
                                            text_color,
                                            this.theme.hover_bg,
                                        )
                                    })
                                }) else {
                                    return div().into_any_element();
                                };
                                let click_view = view.clone();
                                div()
                                    .id(gpui::ElementId::Name(SharedString::from(format!(
                                        "outline-{ix}"
                                    ))))
                                    .w_full()
                                    .pl(px(style.indent))
                                    .pr(px(10.0))
                                    .pt(px(style.pad_top))
                                    .pb(px(style.pad_bottom))
                                    .rounded(px(4.0))
                                    .cursor(CursorStyle::PointingHand)
                                    .text_size(px(style.font_size))
                                    .line_height(px(style.line_height))
                                    .font_weight(style.weight)
                                    .text_color(text_color)
                                    .hover(move |s| s.bg(hover_bg))
                                    .on_click(move |_, window, cx| {
                                        click_view.update(cx, |this, cx| {
                                            this.jump_to_heading(sec_ix, byte, window, cx);
                                        });
                                    })
                                    .child(label)
                                    .into_any_element()
                            })
                            .flex_1()
                            .w_full()
                            .px(px(4.0)),
                        )
                        .into_any_element()
                }),
        )
        .child(
            div()
                .id("outline-resize-handle")
                .w(px(5.0))
                .h_full()
                .flex_shrink_0()
                .cursor(CursorStyle::ResizeLeftRight)
                .hover(|s| s.bg(theme.active_bg))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, ev: &gpui::MouseDownEvent, _, _| {
                        this.resizing_outline = true;
                        this.resize_start_x = ev.position.x;
                        this.resize_start_width = this.outline_width;
                    }),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outline_levels_have_distinct_hierarchy_and_clamp_indent() {
        let styles: Vec<_> = (0..=5).map(|d| outline_item_style(d, 220.0)).collect();
        for pair in styles.windows(2) {
            assert!(
                pair[0].font_size > pair[1].font_size,
                "font sizes must strictly decrease: {pair:?}"
            );
        }
        assert!(styles[0].weight.0 > styles[1].weight.0);
        assert!(styles[1].weight.0 > styles[2].weight.0);
        assert!(styles[2].weight.0 > styles[3].weight.0);
        assert_eq!(styles[0].tone, OutlineTone::Strong);
        assert_eq!(styles[1].tone, OutlineTone::Strong);
        assert_eq!(styles[2].tone, OutlineTone::Text);
        assert_eq!(styles[3].tone, OutlineTone::Muted);

        let narrow_h6 = outline_item_style(5, 140.0);
        assert!(narrow_h6.indent <= 140.0 * 0.42 + 0.01);
        assert!(narrow_h6.indent > outline_item_style(0, 140.0).indent);
    }
}
