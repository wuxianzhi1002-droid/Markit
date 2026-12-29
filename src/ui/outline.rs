use super::MarkItApp;
use gpui::{Context, CursorStyle, MouseButton, SharedString, div, list, prelude::*, px};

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
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme.muted)
                        .child("目录"),
                )
                .child(if app.outline.is_empty() {
                    div()
                        .px(px(14.0))
                        .py(px(8.0))
                        .text_size(px(12.5))
                        .text_color(theme.muted)
                        .child("暂无标题")
                        .into_any_element()
                } else {
                    list(app.outline_list.clone(), move |ix, _window, cx| {
                        let (label, depth, sec_ix, byte, text_color, hover_bg) = {
                            let this = view.read(cx);
                            let entry = &this.outline[ix];
                            (
                                SharedString::from(entry.text.clone()),
                                entry.depth,
                                entry.section_ix,
                                entry.source_start,
                                if entry.depth == 0 {
                                    this.theme.strong
                                } else {
                                    this.theme.text
                                },
                                this.theme.hover_bg,
                            )
                        };
                        let click_view = view.clone();
                        div()
                            .id(gpui::ElementId::Name(SharedString::from(format!(
                                "outline-{ix}"
                            ))))
                            .w_full()
                            .pl(px(12.0 + depth as f32 * 11.0))
                            .pr(px(10.0))
                            .py(px(5.0))
                            .rounded(px(4.0))
                            .cursor(CursorStyle::PointingHand)
                            .text_size(px(if depth == 0 { 13.5 } else { 12.5 }))
                            .line_height(px(19.0))
                            .font_weight(if depth == 0 {
                                gpui::FontWeight::SEMIBOLD
                            } else {
                                gpui::FontWeight::NORMAL
                            })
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
                    .px(px(4.0))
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
