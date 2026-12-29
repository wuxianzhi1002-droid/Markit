use super::{MarkItApp, ViewMode};
use gpui::{
    Context, CursorStyle, SharedString, Window, WindowControlArea, div, prelude::*, px, rgb, svg,
};

pub const TITLEBAR_HEIGHT: f32 = 34.0;

// Hand-crafted pixel-crisp 12x12 monochrome SVG icons (tinted via GPUI .text_color()).
const ICON_MINIMIZE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12"><rect x="1.5" y="5.4" width="9" height="1.2" rx="0.6" fill="black"/></svg>"#;
const ICON_MAXIMIZE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12"><path fill-rule="evenodd" d="M2 1.8h8a0.6 0.6 0 0 1 0.6 0.6v7.2a0.6 0.6 0 0 1-0.6 0.6H2a0.6 0.6 0 0 1-0.6-0.6V2.4A0.6 0.6 0 0 1 2 1.8zm0.6 1.2v6h6.8V3H2.6z" fill="black"/></svg>"#;
const ICON_RESTORE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12"><path fill-rule="evenodd" d="M3.8 1.5h6.1a0.6 0.6 0 0 1 0.6 0.6v6.1a0.6 0.6 0 0 1-0.6 0.6H8.8V7.6h0.5V2.7H4.4v0.5H3.2V2.1a0.6 0.6 0 0 1 0.6-0.6zM2.1 3.7h6.1a0.6 0.6 0 0 1 0.6 0.6v5.6a0.6 0.6 0 0 1-0.6 0.6H2.1a0.6 0.6 0 0 1-0.6-0.6V4.3a0.6 0.6 0 0 1 0.6-0.6zm0.6 1.2v4.4h4.9V4.9H2.7z" fill="black"/></svg>"#;
const ICON_CLOSE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12"><path d="M2.6 1.8L6 5.2l3.4-3.4a0.56 0.56 0 0 1 0.8 0.8L6.8 6l3.4 3.4a0.56 0.56 0 0 1-0.8 0.8L6 6.8l-3.4 3.4a0.56 0.56 0 0 1-0.8-0.8L5.2 6 1.8 2.6a0.56 0.56 0 0 1 0.8-0.8z" fill="black"/></svg>"#;

pub fn render_titlebar(
    app: &MarkItApp,
    window: &Window,
    cx: &mut Context<MarkItApp>,
) -> impl IntoElement {
    let theme = &app.theme;
    let is_mac = cfg!(target_os = "macos");
    let left_pad = if is_mac { px(74.0) } else { px(10.0) };

    let dirty_dot = if app.document.dirty() { "• " } else { "" };
    let path_label = if !app.document.is_open()
        && (matches!(app.mode, ViewMode::Edit | ViewMode::Split) || app.document.dirty())
    {
        format!("{dirty_dot}未命名.md")
    } else {
        format!("{dirty_dot}{}", app.document.titlebar_path())
    };
    let zoom_pct = format!("{:.0}%", app.zoom * 100.0);
    let width_label = if app.settings.full_width {
        "满宽".to_owned()
    } else {
        format!("宽 {:.0}", app.settings.content_width)
    };
    let is_edit = matches!(app.mode, ViewMode::Edit);
    let is_split = matches!(app.mode, ViewMode::Split);
    let maximized = window.is_maximized();
    let icon_color = theme.text;
    let hover_bg = theme.hover_bg;

    let bar_btn = |id: &'static str, label: String, active: bool| {
        div()
            .id(id)
            .px(px(8.0))
            .py(px(3.0))
            .rounded(px(5.0))
            .text_size(px(12.5))
            .cursor(CursorStyle::PointingHand)
            .bg(if active {
                theme.active_bg
            } else {
                gpui::transparent_black()
            })
            .text_color(if active { theme.accent } else { theme.text })
            .hover(move |s| s.bg(hover_bg))
            .child(SharedString::from(label))
    };

    let drag_spacer = |id: &'static str| {
        div()
            .id(id)
            .flex_1()
            .min_w(px(12.0))
            .h_full()
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(gpui::MouseButton::Left, |ev, window, _| {
                if ev.click_count >= 2 {
                    window.zoom_window();
                }
            })
    };

    let win_btn = |id: &'static str, icon: &'static [u8]| {
        div()
            .id(id)
            .w(px(34.0))
            .h(px(26.0))
            .rounded(px(5.0))
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::PointingHand)
            .text_color(icon_color)
            .child(svg().data(icon).w(px(12.0)).h(px(12.0)).text_color(icon_color))
    };

    div()
        .id("markit-titlebar")
        .w_full()
        .h(px(TITLEBAR_HEIGHT))
        .flex_shrink_0()
        .bg(theme.titlebar_bg)
        .border_b_1()
        .border_color(theme.titlebar_border)
        .flex()
        .flex_row()
        .items_center()
        .pl(left_pad)
        .pr(px(if is_mac { 10.0 } else { 4.0 }))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .flex_shrink_0()
                .child(
                    div()
                        .w(px(18.0))
                        .h(px(18.0))
                        .rounded(px(5.0))
                        .bg(theme.accent)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(10.0))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(gpui::white())
                        .child("M"),
                )
                .child(
                    bar_btn("tb-file", "文件".to_owned(), app.file_menu_open)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_file_menu(cx))),
                )
                .child(
                    bar_btn("tb-outline", "目录".to_owned(), app.outline_open)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_outline(cx))),
                ),
        )
        .child(
            // Center region: left drag spacer + clickable path (copies full path) + right drag spacer
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .flex_row()
                .items_center()
                .child(drag_spacer("tb-drag-left"))
                .child(
                    div()
                        .id("tb-copy-path")
                        .max_w(px(460.0))
                        .px(px(8.0))
                        .py(px(3.0))
                        .rounded(px(5.0))
                        .cursor(CursorStyle::PointingHand)
                        .text_size(px(12.5))
                        .text_color(theme.muted)
                        .truncate()
                        .hover(move |s| s.bg(hover_bg))
                        .on_click(cx.listener(|this, _, _, cx| this.copy_document_path(cx)))
                        .child(SharedString::from(path_label)),
                )
                .child(drag_spacer("tb-drag-right")),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .flex_shrink_0()
                .child(
                    bar_btn("tb-width", width_label, app.width_menu_open)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_width_menu(cx))),
                )
                .child(
                    bar_btn("tb-zoom", zoom_pct, false)
                        .on_click(cx.listener(|this, _, _, cx| this.reset_zoom(cx))),
                )
                .child(
                    bar_btn(
                        "tb-mode",
                        if is_edit {
                            "阅读".to_owned()
                        } else {
                            "编辑".to_owned()
                        },
                        is_edit,
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_edit_mode(window, cx))),
                )
                .child(
                    bar_btn("tb-split", "同步预览".to_owned(), is_split)
                        .on_click(cx.listener(|this, _, window, cx| this.toggle_split_mode(window, cx))),
                )
                .child(
                    bar_btn("tb-theme", "外观".to_owned(), app.theme_modal_open)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_theme_modal(cx))),
                )
                .when(!is_mac, |d| {
                    d.child(div().w(px(6.0)))
                        .child(
                            win_btn("tb-min", ICON_MINIMIZE)
                                .hover(move |s| s.bg(hover_bg))
                                .window_control_area(WindowControlArea::Min)
                                .on_click(|_, window, _| window.minimize_window()),
                        )
                        .child(
                            win_btn(
                                "tb-max",
                                if maximized { ICON_RESTORE } else { ICON_MAXIMIZE },
                            )
                            .hover(move |s| s.bg(hover_bg))
                            .window_control_area(WindowControlArea::Max)
                            .on_click(|_, window, _| window.zoom_window()),
                        )
                        .child(
                            div()
                                .id("tb-close")
                                .group("tb-close")
                                .w(px(34.0))
                                .h(px(26.0))
                                .rounded(px(5.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor(CursorStyle::PointingHand)
                                .hover(|s| s.bg(rgb(0xe81123)))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.request_close_window(window, cx);
                                }))
                                .child(
                                    svg()
                                        .data(ICON_CLOSE)
                                        .w(px(12.0))
                                        .h(px(12.0))
                                        .text_color(icon_color)
                                        .group_hover("tb-close", |s| s.text_color(gpui::white())),
                                ),
                        )
                }),
        )
}
