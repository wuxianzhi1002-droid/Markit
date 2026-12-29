use super::{MarkItApp, ViewMode};
use gpui::{
    AnyView, App, Context, CursorStyle, ElementId, MouseButton, Render, SharedString, Window,
    WindowControlArea, div, prelude::*, px, rgb, svg,
};
use std::time::Duration;

pub const TITLEBAR_HEIGHT: f32 = 34.0;
pub const TAB_BAR_HEIGHT: f32 = 28.0;
const TOOLTIP_DELAY: Duration = Duration::from_millis(220);

// Lucide-style 24x24 linear monochrome SVG icons (tinted directly on svg() via .text_color()).
pub const ICON_FILE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="M10 13H8"/><path d="M16 17H8"/><path d="M16 13h-2"/></svg>"#;
pub const ICON_PANEL_LEFT: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="18" x="3" y="3" rx="2"/><path d="M9 3v18"/></svg>"#;
pub const ICON_WIDTH: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m18 8 4 4-4 4"/><path d="M2 12h20"/><path d="m6 8-4 4 4 4"/></svg>"#;
pub const ICON_ZOOM: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"/><line x1="21" x2="16.65" y1="21" y2="16.65"/><line x1="11" x2="11" y1="8" y2="14"/><line x1="8" x2="14" y1="11" y2="11"/></svg>"#;
pub const ICON_MODE_READ: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M2 3h6a4 4 0 0 1 4 4v14a3 3 0 0 0-3-3H2z"/><path d="M22 3h-6a4 4 0 0 0-4 4v14a3 3 0 0 1 3-3h7z"/></svg>"#;
pub const ICON_MODE_EDIT: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m18 16 4-4-4-4"/><path d="m6 8-4 4 4 4"/><path d="m14.5 4-5 16"/></svg>"#;
pub const ICON_MODE_SPLIT: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="18" x="3" y="3" rx="2"/><path d="M12 3v18"/></svg>"#;
pub const ICON_CHEVRON_DOWN: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"#;
pub const ICON_CHEVRON_RIGHT: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>"#;
pub const ICON_SWAP_SPLIT: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M8 3 4 7l4 4"/><path d="M4 7h16"/><path d="m16 21 4-4-4-4"/><path d="M20 17H4"/></svg>"#;
pub const ICON_PALETTE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="13.5" cy="6.5" r=".5" fill="black"/><circle cx="17.5" cy="10.5" r=".5" fill="black"/><circle cx="8.5" cy="7.5" r=".5" fill="black"/><circle cx="6.5" cy="12.5" r=".5" fill="black"/><path d="M12 2C6.5 2 2 6.5 2 12s4.5 10 10 10c.926 0 1.648-.746 1.648-1.688 0-.437-.18-.835-.437-1.125-.29-.289-.438-.652-.438-1.125a1.64 1.64 0 0 1 1.668-1.668h1.996c3.051 0 5.555-2.503 5.555-5.554C21.965 6.012 17.461 2 12 2z"/></svg>"#;
pub const ICON_PLUS: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14"/><path d="M12 5v14"/></svg>"#;

// Hand-crafted pixel-crisp 12x12 monochrome SVG window controls.
const ICON_MINIMIZE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12"><rect x="1.5" y="5.4" width="9" height="1.2" rx="0.6" fill="black"/></svg>"#;
const ICON_MAXIMIZE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12"><path fill-rule="evenodd" d="M2 1.8h8a0.6 0.6 0 0 1 0.6 0.6v7.2a0.6 0.6 0 0 1-0.6 0.6H2a0.6 0.6 0 0 1-0.6-0.6V2.4A0.6 0.6 0 0 1 2 1.8zm0.6 1.2v6h6.8V3H2.6z" fill="black"/></svg>"#;
const ICON_RESTORE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12"><path fill-rule="evenodd" d="M3.8 1.5h6.1a0.6 0.6 0 0 1 0.6 0.6v6.1a0.6 0.6 0 0 1-0.6 0.6H8.8V7.6h0.5V2.7H4.4v0.5H3.2V2.1a0.6 0.6 0 0 1 0.6-0.6zM2.1 3.7h6.1a0.6 0.6 0 0 1 0.6 0.6v5.6a0.6 0.6 0 0 1-0.6 0.6H2.1a0.6 0.6 0 0 1-0.6-0.6V4.3a0.6 0.6 0 0 1 0.6-0.6zm0.6 1.2v4.4h4.9V4.9H2.7z" fill="black"/></svg>"#;
const ICON_CLOSE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12"><path d="M2.6 1.8L6 5.2l3.4-3.4a0.56 0.56 0 0 1 0.8 0.8L6.8 6l3.4 3.4a0.56 0.56 0 0 1-0.8 0.8L6 6.8l-3.4 3.4a0.56 0.56 0 0 1-0.8-0.8L5.2 6 1.8 2.6a0.56 0.56 0 0 1 0.8-0.8z" fill="black"/></svg>"#;

pub struct TextTooltip {
    label: SharedString,
    is_dark: bool,
}

impl Render for TextTooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(8.0))
            .py(px(4.0))
            .rounded(px(6.0))
            .bg(if self.is_dark {
                rgb(0x2b3344)
            } else {
                rgb(0x1e2430)
            })
            .border_1()
            .border_color(if self.is_dark {
                rgb(0x3f4c63)
            } else {
                rgb(0x323b4e)
            })
            .shadow_md()
            .text_size(px(11.5))
            .text_color(rgb(0xf4f7fb))
            .child(self.label.clone())
    }
}

pub fn make_tooltip(
    label: impl Into<SharedString>,
    is_dark: bool,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let label: SharedString = label.into();
    move |_, cx| {
        let label = label.clone();
        cx.new(|_| TextTooltip { label, is_dark }).into()
    }
}

pub fn render_titlebar(
    app: &MarkItApp,
    window: &Window,
    cx: &mut Context<MarkItApp>,
) -> impl IntoElement {
    let theme = &app.theme;
    let tab = app.tab();
    let is_mac = cfg!(target_os = "macos");
    let is_dark = theme.is_dark;
    let left_pad = if is_mac { px(74.0) } else { px(10.0) };

    let dirty_dot = if tab.document.dirty() { "• " } else { "" };
    let path_label = if !tab.document.is_open()
        && (matches!(tab.mode, ViewMode::Edit | ViewMode::Split) || tab.document.dirty())
    {
        format!("{dirty_dot}未命名.md")
    } else {
        format!("{dirty_dot}{}", tab.document.titlebar_path())
    };
    let path_tooltip = if tab.document.is_open() {
        format!("{}（点击复制完整路径）", tab.document.path.display())
    } else {
        "未保存文档（Ctrl+S / ⌘S 保存）".to_owned()
    };

    let zoom_pct = format!("{:.0}%", app.zoom * 100.0);
    let zoom_modified = (app.zoom - 1.0).abs() > 0.01;
    let width_tooltip = if app.settings.full_width {
        "正文宽度：铺满窗口".to_owned()
    } else {
        format!("正文宽度：{:.0} px", app.settings.content_width)
    };
    let (mode_icon, mode_name) = match tab.mode {
        ViewMode::Read => (ICON_MODE_READ, "阅读模式"),
        ViewMode::Edit => (ICON_MODE_EDIT, "源码编辑"),
        ViewMode::Split => (ICON_MODE_SPLIT, "同步预览"),
    };
    let is_split = matches!(tab.mode, ViewMode::Split);
    let swap_tooltip = if app.settings.split_editor_left {
        "互换左右分屏（当前：左源码 / 右预览）"
    } else {
        "互换左右分屏（当前：左预览 / 右源码）"
    };
    let maximized = window.is_maximized();
    let icon_color = theme.text;
    let accent = theme.accent;
    let hover_bg = theme.hover_bg;
    let active_bg = theme.active_bg;

    let icon_btn = |id: &'static str, icon: &'static [u8], tip: String, active: bool| {
        let fg = if active { accent } else { icon_color };
        div()
            .id(id)
            .w(px(30.0))
            .h(px(28.0))
            .rounded(px(5.0))
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::PointingHand)
            .bg(if active {
                active_bg
            } else {
                gpui::transparent_black()
            })
            .hover(move |s| s.bg(hover_bg))
            .tooltip(make_tooltip(tip, is_dark))
            .tooltip_show_delay(TOOLTIP_DELAY)
            .child(svg().data(icon).w(px(16.5)).h(px(16.5)).text_color(fg))
    };

    let drag_spacer = |id: &'static str| {
        div()
            .id(id)
            .flex_1()
            .min_w(px(12.0))
            .h_full()
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(MouseButton::Left, |ev, window, _| {
                if ev.click_count >= 2 {
                    window.zoom_window();
                }
            })
    };

    let win_btn = |id: &'static str, icon: &'static [u8]| {
        div()
            .id(id)
            .w(px(34.0))
            .h(px(28.0))
            .rounded(px(5.0))
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::PointingHand)
            .child(svg().data(icon).w(px(13.2)).h(px(13.2)).text_color(icon_color))
    };

    let mode_fg = if app.mode_menu_open || is_split || matches!(tab.mode, ViewMode::Edit) {
        accent
    } else {
        icon_color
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
                        .w(px(20.0))
                        .h(px(20.0))
                        .mr(px(2.0))
                        .rounded(px(5.5))
                        .bg(theme.accent)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11.0))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(gpui::white())
                        .child("M"),
                )
                .child(
                    icon_btn("tb-file", ICON_FILE, "文件菜单".to_owned(), app.file_menu_open)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_file_menu(cx))),
                )
                .child(
                    icon_btn(
                        "tb-outline",
                        ICON_PANEL_LEFT,
                        if is_mac {
                            "目录（⌘B）".to_owned()
                        } else {
                            "目录（Ctrl+B）".to_owned()
                        },
                        app.outline_open,
                    )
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
                        .tooltip(make_tooltip(path_tooltip, is_dark))
                        .tooltip_show_delay(TOOLTIP_DELAY)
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
                .gap(px(3.0))
                .flex_shrink_0()
                .child(
                    icon_btn("tb-width", ICON_WIDTH, width_tooltip, app.width_menu_open)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_width_menu(cx))),
                )
                .child(
                    icon_btn(
                        "tb-zoom",
                        ICON_ZOOM,
                        format!("页面缩放：{zoom_pct}（点击重置）"),
                        zoom_modified,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.reset_zoom(cx))),
                )
                .child(
                    div()
                        .id("tb-mode")
                        .h(px(28.0))
                        .px(px(6.0))
                        .rounded(px(5.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(2.0))
                        .cursor(CursorStyle::PointingHand)
                        .bg(if app.mode_menu_open {
                            active_bg
                        } else {
                            gpui::transparent_black()
                        })
                        .hover(move |s| s.bg(hover_bg))
                        .tooltip(make_tooltip(format!("视图模式：{mode_name}"), is_dark))
                        .tooltip_show_delay(TOOLTIP_DELAY)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_mode_menu(cx)))
                        .child(
                            svg()
                                .data(mode_icon)
                                .w(px(16.5))
                                .h(px(16.5))
                                .text_color(mode_fg),
                        )
                        .child(
                            svg()
                                .data(ICON_CHEVRON_DOWN)
                                .w(px(11.0))
                                .h(px(11.0))
                                .text_color(theme.muted),
                        ),
                )
                .when(is_split, |d| {
                    d.child(
                        icon_btn(
                            "tb-split-swap",
                            ICON_SWAP_SPLIT,
                            swap_tooltip.to_owned(),
                            app.settings.split_editor_left,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_split_swap(cx))),
                    )
                })
                .child(
                    icon_btn(
                        "tb-theme",
                        ICON_PALETTE,
                        "外观与设置".to_owned(),
                        app.theme_modal_open,
                    )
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
                                .h(px(28.0))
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
                                        .w(px(13.2))
                                        .h(px(13.2))
                                        .text_color(icon_color)
                                        .group_hover("tb-close", |s| s.text_color(gpui::white())),
                                ),
                        )
                }),
        )
}

pub fn render_tab_bar(app: &MarkItApp, cx: &mut Context<MarkItApp>) -> Option<impl IntoElement> {
    if app.tabs.len() < 2 {
        return None;
    }
    let theme = &app.theme;
    let is_dark = theme.is_dark;
    let hover_bg = theme.hover_bg;
    let paper_bg = theme.paper_bg;
    let border = theme.titlebar_border;
    let strong = theme.strong;
    let muted = theme.muted;
    let accent = theme.accent;
    let active_ix = app.active_tab;
    let new_tab_tip = if cfg!(target_os = "macos") {
        "新建标签页（⌘T）"
    } else {
        "新建标签页（Ctrl+T）"
    };

    let tab_items: Vec<_> = app
        .tabs
        .iter()
        .enumerate()
        .map(|(ix, tab)| {
            let is_active = ix == active_ix;
            let tab_id = tab.id;
            let title = tab.tab_title();
            let dirty = tab.document.dirty();
            let tip = if tab.document.is_open() {
                tab.document.path.display().to_string()
            } else {
                "未命名.md".to_owned()
            };
            div()
                .id(ElementId::Name(SharedString::from(format!("tab-{tab_id}"))))
                .flex_1()
                .min_w(px(84.0))
                .max_w(px(220.0))
                .h(px(24.0))
                .px(px(8.0))
                .rounded_t(px(6.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(5.0))
                .cursor(CursorStyle::PointingHand)
                .bg(if is_active {
                    paper_bg
                } else {
                    gpui::transparent_black()
                })
                .when(is_active, |d| {
                    d.border_t_1().border_l_1().border_r_1().border_color(border)
                })
                .when(!is_active, |d| d.hover(move |s| s.bg(hover_bg)))
                .tooltip(make_tooltip(tip, is_dark))
                .tooltip_show_delay(TOOLTIP_DELAY)
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.request_close_tab_by_id(tab_id, window, cx);
                    }),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.activate_tab(ix, Some(window), cx);
                }))
                .when(dirty, |d| {
                    d.child(
                        div()
                            .w(px(6.0))
                            .h(px(6.0))
                            .rounded_full()
                            .flex_shrink_0()
                            .bg(accent),
                    )
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.0))
                        .font_weight(if is_active {
                            gpui::FontWeight::MEDIUM
                        } else {
                            gpui::FontWeight::NORMAL
                        })
                        .text_color(if is_active { strong } else { muted })
                        .truncate()
                        .child(SharedString::from(title)),
                )
                .child(
                    div()
                        .id(ElementId::Name(SharedString::from(format!(
                            "tab-close-{tab_id}"
                        ))))
                        .w(px(16.0))
                        .h(px(16.0))
                        .rounded(px(4.0))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .hover(move |s| s.bg(hover_bg))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.request_close_tab_by_id(tab_id, window, cx);
                        }))
                        .child(
                            svg()
                                .data(ICON_CLOSE)
                                .w(px(10.0))
                                .h(px(10.0))
                                .text_color(muted),
                        ),
                )
        })
        .collect();

    Some(
        div()
            .id("markit-tab-bar")
            .w_full()
            .h(px(TAB_BAR_HEIGHT))
            .flex_shrink_0()
            .bg(theme.titlebar_bg)
            .border_b_1()
            .border_color(border)
            .px(px(8.0))
            .pt(px(3.0))
            .flex()
            .flex_row()
            .items_end()
            .gap(px(4.0))
            .children(tab_items)
            .child(
                div()
                    .id("tab-new-btn")
                    .w(px(24.0))
                    .h(px(22.0))
                    .mb(px(2.0))
                    .rounded(px(5.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(hover_bg))
                    .tooltip(make_tooltip(new_tab_tip, is_dark))
                    .tooltip_show_delay(TOOLTIP_DELAY)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.new_tab_in_window(window, cx);
                    }))
                    .child(
                        svg()
                            .data(ICON_PLUS)
                            .w(px(14.3))
                            .h(px(14.3))
                            .text_color(muted),
                    ),
            ),
    )
}
