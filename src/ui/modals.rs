use super::{ContextMenuState, MarkItApp, PendingAction};
use crate::{
    media,
    settings::{MAX_CONTENT_WIDTH, MIN_CONTENT_WIDTH},
    theme::{
        MAX_BODY_SIZE, MAX_CODE_SIZE, MAX_LINE_HEIGHT, MAX_PARAGRAPH_GAP, MIN_BODY_SIZE,
        MIN_CODE_SIZE, MIN_LINE_HEIGHT, MIN_PARAGRAPH_GAP, ThemePreset,
    },
};
use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, Element, ElementId, ElementInputHandler,
    Entity, EntityInputHandler, FocusHandle, Focusable, GlobalElementId, InspectorElementId,
    LayoutId, MouseButton, Pixels, Point, Render, SharedString, Style, TextRun, UTF16Selection,
    Window, actions, div, point, prelude::*, px, relative, size,
};
use std::ops::Range;

actions!(
    markit_find,
    [FindBackspace, FindEnter, FindEscape, FindSelectAll, FindPaste]
);

pub struct FindInput {
    pub focus_handle: FocusHandle,
    pub text: String,
    pub selected_range: Range<usize>,
    marked_range: Option<Range<usize>>,
    on_submit: Option<Box<dyn Fn(&mut Window, &mut App)>>,
    on_change: Option<Box<dyn Fn(String, &mut Window, &mut App)>>,
    on_escape: Option<Box<dyn Fn(&mut Window, &mut App)>>,
}

impl Focusable for FindInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl FindInput {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            text: String::new(),
            selected_range: 0..0,
            marked_range: None,
            on_submit: None,
            on_change: None,
            on_escape: None,
        }
    }

    pub fn set_callbacks(
        &mut self,
        on_change: impl Fn(String, &mut Window, &mut App) + 'static,
        on_submit: impl Fn(&mut Window, &mut App) + 'static,
        on_escape: impl Fn(&mut Window, &mut App) + 'static,
    ) {
        self.on_change = Some(Box::new(on_change));
        self.on_submit = Some(Box::new(on_submit));
        self.on_escape = Some(Box::new(on_escape));
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        self.text[..offset.min(self.text.len())].encode_utf16().count()
    }

    fn offset_from_utf16(&self, utf16: usize) -> usize {
        let mut seen = 0;
        for (ix, ch) in self.text.char_indices() {
            if seen >= utf16 {
                return ix;
            }
            seen += ch.len_utf16();
        }
        self.text.len()
    }

    fn clamp(&self, mut ix: usize) -> usize {
        ix = ix.min(self.text.len());
        while ix > 0 && !self.text.is_char_boundary(ix) {
            ix -= 1;
        }
        ix
    }

    fn emit_change(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(cb) = &self.on_change {
            cb(self.text.clone(), window, cx);
        }
    }
}

impl EntityInputHandler for FindInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let a = self.clamp(self.offset_from_utf16(range_utf16.start));
        let b = self.clamp(self.offset_from_utf16(range_utf16.end));
        actual.replace(self.offset_to_utf16(a)..self.offset_to_utf16(b));
        Some(self.text[a..b].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.offset_to_utf16(self.selected_range.start)
                ..self.offset_to_utf16(self.selected_range.end),
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|r| self.offset_to_utf16(r.start)..self.offset_to_utf16(r.end))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let r = range_utf16
            .map(|r| self.offset_from_utf16(r.start)..self.offset_from_utf16(r.end))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());
        let a = self.clamp(r.start);
        let b = self.clamp(r.end.max(a));
        let clean = new_text.replace(['\r', '\n'], "");
        self.text.replace_range(a..b, &clean);
        self.marked_range = None;
        let c = a + clean.len();
        self.selected_range = c..c;
        self.emit_change(window, cx);
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_sel: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let r = range_utf16
            .map(|r| self.offset_from_utf16(r.start)..self.offset_from_utf16(r.end))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());
        let a = self.clamp(r.start);
        let b = self.clamp(r.end.max(a));
        let clean = new_text.replace(['\r', '\n'], "");
        self.text.replace_range(a..b, &clean);
        self.marked_range = (!clean.is_empty()).then_some(a..a + clean.len());
        let base_u16 = self.offset_to_utf16(a);
        let len_u16 = clean.encode_utf16().count();
        self.selected_range = new_sel
            .map(|s| {
                self.offset_from_utf16(base_u16 + s.start.min(len_u16))
                    ..self.offset_from_utf16(base_u16 + s.end.min(len_u16))
            })
            .unwrap_or_else(|| a + clean.len()..a + clean.len());
        self.emit_change(window, cx);
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(Bounds::new(bounds.origin, size(px(2.0), bounds.size.height)))
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.offset_to_utf16(self.selected_range.end))
    }
}

struct FindHost(Entity<FindInput>);

impl Element for FindHost {
    type RequestLayoutState = ();
    type PrepaintState = ();
    fn id(&self) -> Option<ElementId> { None }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> { None }
    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = px(24.0).into();
        (window.request_layout(style, [], cx), ())
    }
    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut Window, _: &mut App) {}
    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        let (focus, text, focused) = {
            let input = self.0.read(cx);
            (input.focus_handle.clone(), input.text.clone(), input.focus_handle.is_focused(window))
        };
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.0.clone()), cx);
        let display = if text.is_empty() {
            "查找…".to_owned()
        } else {
            text.clone()
        };
        let color = if text.is_empty() {
            gpui::rgba(0x808080aa).into()
        } else {
            window.text_style().color
        };
        let run = TextRun {
            len: display.len(),
            font: window.text_style().font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shaped = window
            .text_system()
            .shape_line(SharedString::from(display), px(13.0), &[run], None);
        let _ = shaped.paint(
            point(bounds.left() + px(4.0), bounds.top() + px(3.0)),
            px(18.0),
            gpui::TextAlign::Left,
            None,
            window,
            cx,
        );
        if focused && !text.is_empty() {
            let x = bounds.left() + px(4.0) + shaped.x_for_index(text.len());
            window.paint_quad(gpui::fill(
                Bounds::new(point(x, bounds.top() + px(4.0)), size(px(1.5), px(16.0))),
                color,
            ));
        }
    }
}

impl Render for FindInput {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        div()
            .id("markit-find-input")
            .w(px(190.0))
            .h(px(26.0))
            .px(px(6.0))
            .rounded(px(5.0))
            .border_1()
            .border_color(gpui::rgba(0x8899bb88))
            .flex()
            .items_center()
            .cursor(CursorStyle::IBeam)
            .key_context("FindInput")
            .track_focus(&self.focus_handle)
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                window.focus(&this.focus_handle, cx);
            }))
            .on_action(cx.listener(|this, _: &FindBackspace, window, cx| {
                if !this.selected_range.is_empty() {
                    this.replace_text_in_range(None, "", window, cx);
                } else if this.selected_range.start > 0 {
                    let prev = this.text[..this.selected_range.start]
                        .char_indices()
                        .next_back()
                        .map(|(i, _)| i)
                        .unwrap_or(0);
                    this.selected_range = prev..this.selected_range.end;
                    this.replace_text_in_range(None, "", window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &FindEnter, window, cx| {
                if let Some(cb) = this.on_submit.take() {
                    cb(window, cx);
                    this.on_submit = Some(cb);
                }
            }))
            .on_action(cx.listener(|this, _: &FindEscape, window, cx| {
                if let Some(cb) = this.on_escape.take() {
                    cb(window, cx);
                    this.on_escape = Some(cb);
                }
            }))
            .on_action(cx.listener(|this, _: &FindSelectAll, _, cx| {
                this.selected_range = 0..this.text.len();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &FindPaste, window, cx| {
                if let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    this.replace_text_in_range(None, &t, window, cx);
                }
            }))
            .child(FindHost(entity))
    }
}

pub fn render_file_menu(
    app: &MarkItApp,
    window: &Window,
    cx: &mut Context<MarkItApp>,
) -> impl IntoElement {
    let theme = &app.theme;
    let recent = app.recent.paths.clone();
    let vp_h = f32::from(window.viewport_size().height);
    let max_recent = (((vp_h - 220.0) / 40.0).floor() as usize).clamp(3, 10);

    let item = |id: &'static str, label: &'static str, shortcut: &'static str| {
        div()
            .id(id)
            .w_full()
            .px(px(12.0))
            .py(px(6.0))
            .rounded(px(5.0))
            .flex()
            .flex_row()
            .justify_between()
            .items_center()
            .text_size(px(13.0))
            .text_color(theme.text)
            .cursor(CursorStyle::PointingHand)
            .hover(|s| s.bg(theme.hover_bg))
            .child(label)
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(theme.muted)
                    .child(shortcut),
            )
    };

    let new_key = if cfg!(target_os = "macos") { "⌘N" } else { "Ctrl+N" };
    let open_key = if cfg!(target_os = "macos") { "⌘O" } else { "Ctrl+O" };
    let save_as_key = if cfg!(target_os = "macos") { "⇧⌘S" } else { "Ctrl+Shift+S" };
    let pdf_key = if cfg!(target_os = "macos") { "⇧⌘P" } else { "Ctrl+Shift+P" };

    // Merged 新建 / 新开窗口 (single entry, single shortcut); NO 保存 button (Ctrl+S saves directly).
    div()
        .id("markit-file-menu")
        .occlude()
        .absolute()
        .left(px(12.0))
        .top(px(36.0))
        .w(px(308.0))
        .p(px(6.0))
        .rounded(px(10.0))
        .bg(theme.modal_bg)
        .border_1()
        .border_color(theme.panel_border)
        .shadow_lg()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
            this.file_menu_open = false;
            cx.notify();
        }))
        .child(
            item("fm-new", "新建 / 新开窗口", new_key)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.file_menu_open = false;
                    this.request_new_document(window, cx);
                })),
        )
        .child(
            item("fm-open", "打开…", open_key)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.file_menu_open = false;
                    this.request_open_dialog(window, cx);
                })),
        )
        .child(
            item("fm-save-as", "另存为…", save_as_key)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.file_menu_open = false;
                    this.request_save_as_dialog(window, cx, None);
                })),
        )
        .child(
            item("fm-pdf", "导出为 PDF…", pdf_key)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.file_menu_open = false;
                    this.request_export_pdf_dialog(window, cx);
                })),
        )
        .child(div().my(px(4.0)).h(px(1.0)).bg(theme.line))
        .child(
            div()
                .px(px(12.0))
                .py(px(3.0))
                .text_size(px(11.5))
                .text_color(theme.muted)
                .child("最近打开"),
        )
        .children(if recent.is_empty() {
            vec![
                div()
                    .px(px(12.0))
                    .py(px(5.0))
                    .text_size(px(12.0))
                    .text_color(theme.muted)
                    .child("暂无记录")
                    .into_any_element(),
            ]
        } else {
            recent
                .into_iter()
                .take(max_recent)
                .enumerate()
                .map(|(ix, path)| {
                    let file_name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.display().to_string());
                    let parent_dir = crate::document::short_parent_dir(&path, 2, 40);
                    let p_open = path.clone();
                    div()
                        .id(ElementId::Name(SharedString::from(format!("fm-rec-{ix}"))))
                        .w_full()
                        .px(px(12.0))
                        .py(px(4.5))
                        .rounded(px(5.0))
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .cursor(CursorStyle::PointingHand)
                        .hover(|s| s.bg(theme.hover_bg))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.file_menu_open = false;
                            this.request_open_path(p_open.clone(), window, cx);
                        }))
                        .child(
                            div()
                                .w_full()
                                .text_size(px(12.5))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(theme.text)
                                .truncate()
                                .child(SharedString::from(file_name)),
                        )
                        .when(!parent_dir.is_empty(), |d| {
                            d.child(
                                div()
                                    .w_full()
                                    .text_size(px(11.0))
                                    .text_color(theme.muted)
                                    .truncate()
                                    .child(SharedString::from(parent_dir)),
                            )
                        })
                        .into_any_element()
                })
                .collect()
        })
}

pub fn render_width_menu(app: &MarkItApp, cx: &mut Context<MarkItApp>) -> impl IntoElement {
    let theme = &app.theme;
    let cur = app.settings.content_width;
    let full = app.settings.full_width;

    let preset_btn = |id: &'static str, label: &'static str, active: bool| {
        div()
            .id(id)
            .w_full()
            .px(px(12.0))
            .py(px(5.0))
            .rounded(px(5.0))
            .text_size(px(12.5))
            .cursor(CursorStyle::PointingHand)
            .bg(if active {
                theme.active_bg
            } else {
                gpui::transparent_black()
            })
            .text_color(if active { theme.accent } else { theme.text })
            .hover(|s| s.bg(theme.hover_bg))
            .child(label)
    };

    div()
        .id("markit-width-menu")
        .occlude()
        .absolute()
        .right(px(210.0))
        .top(px(36.0))
        .w(px(176.0))
        .p(px(6.0))
        .rounded(px(10.0))
        .bg(theme.modal_bg)
        .border_1()
        .border_color(theme.panel_border)
        .shadow_lg()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
            this.width_menu_open = false;
            cx.notify();
        }))
        .children([640.0, 760.0, 960.0, 1200.0].into_iter().map(|w| {
            let active = !full && (cur - w).abs() < 1.0;
            let id = match w as u32 {
                640 => "wm-640",
                760 => "wm-760",
                960 => "wm-960",
                _ => "wm-1200",
            };
            let label = match w as u32 {
                640 => "紧凑 640 px",
                760 => "标准 760 px",
                960 => "宽屏 960 px",
                _ => "超宽 1200 px",
            };
            preset_btn(id, label, active).on_click(cx.listener(move |this, _, _, cx| {
                this.set_content_width(w, false, cx);
                this.width_menu_open = false;
            }))
        }))
        .child(
            preset_btn("wm-full", "铺满窗口", full).on_click(cx.listener(|this, _, _, cx| {
                this.set_content_width(this.settings.content_width, true, cx);
                this.width_menu_open = false;
            })),
        )
        .child(div().my(px(4.0)).h(px(1.0)).bg(theme.line))
        .child(
            div()
                .flex()
                .flex_row()
                .justify_between()
                .px(px(6.0))
                .py(px(2.0))
                .items_center()
                .child(
                    div()
                        .id("wm-dec")
                        .px(px(10.0))
                        .py(px(3.0))
                        .rounded(px(4.0))
                        .border_1()
                        .border_color(theme.button_border)
                        .bg(theme.button_bg)
                        .text_size(px(12.0))
                        .cursor(CursorStyle::PointingHand)
                        .on_click(cx.listener(|this, _, _, cx| {
                            let w = (this.settings.content_width - 40.0)
                                .clamp(MIN_CONTENT_WIDTH, MAX_CONTENT_WIDTH);
                            this.set_content_width(w, false, cx);
                        }))
                        .child("−40"),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(theme.muted)
                        .child(format!("{:.0}", cur)),
                )
                .child(
                    div()
                        .id("wm-inc")
                        .px(px(10.0))
                        .py(px(3.0))
                        .rounded(px(4.0))
                        .border_1()
                        .border_color(theme.button_border)
                        .bg(theme.button_bg)
                        .text_size(px(12.0))
                        .cursor(CursorStyle::PointingHand)
                        .on_click(cx.listener(|this, _, _, cx| {
                            let w = (this.settings.content_width + 40.0)
                                .clamp(MIN_CONTENT_WIDTH, MAX_CONTENT_WIDTH);
                            this.set_content_width(w, false, cx);
                        }))
                        .child("+40"),
                ),
        )
}

pub fn render_find_bar(app: &MarkItApp, cx: &mut Context<MarkItApp>) -> impl IntoElement {
    let theme = &app.theme;
    let count_text = if app.search_matches.is_empty() {
        if app.search_query.is_empty() {
            String::new()
        } else {
            "0 / 0".to_owned()
        }
    } else {
        format!("{} / {}", app.search_index + 1, app.search_matches.len())
    };
    let btn = |id: &'static str, label: &'static str| {
        div()
            .id(id)
            .px(px(7.0))
            .py(px(3.0))
            .rounded(px(4.0))
            .text_size(px(12.5))
            .text_color(theme.text)
            .cursor(CursorStyle::PointingHand)
            .hover(|s| s.bg(theme.hover_bg))
            .child(label)
    };

    div()
        .id("markit-find-bar")
        .occlude()
        .absolute()
        .right(px(18.0))
        .top(px(42.0))
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(8.0))
        .bg(theme.modal_bg)
        .border_1()
        .border_color(theme.panel_border)
        .shadow_md()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .child(app.find_input.clone())
        .child(
            div()
                .text_size(px(11.5))
                .text_color(theme.muted)
                .child(SharedString::from(count_text)),
        )
        .child(btn("find-prev", "↑").on_click(cx.listener(|this, _, _, cx| this.step_search(-1, cx))))
        .child(btn("find-next", "↓").on_click(cx.listener(|this, _, _, cx| this.step_search(1, cx))))
        .child(btn("find-close", "×").on_click(cx.listener(|this, _, _, cx| this.close_find(cx))))
}

pub fn render_theme_modal(app: &MarkItApp, cx: &mut Context<MarkItApp>) -> impl IntoElement {
    let theme = &app.theme;
    let cfg = &app.settings.theme;
    let pdf_css_on = app.settings.pdf_custom_css_enabled;

    let step_row = |label: &'static str,
                    value: String,
                    dec_id: &'static str,
                    inc_id: &'static str,
                    on_dec: Box<dyn Fn(&mut MarkItApp, &mut Context<MarkItApp>)>,
                    on_inc: Box<dyn Fn(&mut MarkItApp, &mut Context<MarkItApp>)>,
                    cx: &mut Context<MarkItApp>| {
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(div().text_size(px(13.0)).text_color(theme.text).child(label))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .id(dec_id)
                            .w(px(26.0))
                            .h(px(24.0))
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(theme.button_border)
                            .bg(theme.button_bg)
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor(CursorStyle::PointingHand)
                            .text_color(theme.text)
                            .on_click(cx.listener(move |this, _, _, cx| on_dec(this, cx)))
                            .child("−"),
                    )
                    .child(
                        div()
                            .w(px(54.0))
                            .text_center()
                            .text_size(px(12.5))
                            .text_color(theme.text)
                            .child(SharedString::from(value)),
                    )
                    .child(
                        div()
                            .id(inc_id)
                            .w(px(26.0))
                            .h(px(24.0))
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(theme.button_border)
                            .bg(theme.button_bg)
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor(CursorStyle::PointingHand)
                            .text_color(theme.text)
                            .on_click(cx.listener(move |this, _, _, cx| on_inc(this, cx)))
                            .child("+"),
                    ),
            )
    };

    let row_size = step_row(
        "正文字号",
        format!("{:.0} px", cfg.body_size),
        "ts-size-dec",
        "ts-size-inc",
        Box::new(|t, cx| {
            t.settings.theme.body_size = (t.settings.theme.body_size - 1.0).clamp(MIN_BODY_SIZE, MAX_BODY_SIZE);
            t.apply_settings_change(cx);
        }),
        Box::new(|t, cx| {
            t.settings.theme.body_size = (t.settings.theme.body_size + 1.0).clamp(MIN_BODY_SIZE, MAX_BODY_SIZE);
            t.apply_settings_change(cx);
        }),
        cx,
    );
    let row_lh = step_row(
        "正文行高",
        format!("{:.2}", cfg.line_height),
        "ts-lh-dec",
        "ts-lh-inc",
        Box::new(|t, cx| {
            t.settings.theme.line_height =
                ((t.settings.theme.line_height - 0.05) * 100.0).round() / 100.0;
            t.settings.theme.line_height =
                t.settings.theme.line_height.clamp(MIN_LINE_HEIGHT, MAX_LINE_HEIGHT);
            t.apply_settings_change(cx);
        }),
        Box::new(|t, cx| {
            t.settings.theme.line_height =
                ((t.settings.theme.line_height + 0.05) * 100.0).round() / 100.0;
            t.settings.theme.line_height =
                t.settings.theme.line_height.clamp(MIN_LINE_HEIGHT, MAX_LINE_HEIGHT);
            t.apply_settings_change(cx);
        }),
        cx,
    );
    let row_gap = step_row(
        "段落间距",
        format!("{:.0} px", cfg.paragraph_gap),
        "ts-gap-dec",
        "ts-gap-inc",
        Box::new(|t, cx| {
            t.settings.theme.paragraph_gap =
                (t.settings.theme.paragraph_gap - 2.0).clamp(MIN_PARAGRAPH_GAP, MAX_PARAGRAPH_GAP);
            t.apply_settings_change(cx);
        }),
        Box::new(|t, cx| {
            t.settings.theme.paragraph_gap =
                (t.settings.theme.paragraph_gap + 2.0).clamp(MIN_PARAGRAPH_GAP, MAX_PARAGRAPH_GAP);
            t.apply_settings_change(cx);
        }),
        cx,
    );
    let row_code = step_row(
        "代码字号",
        format!("{:.0} px", cfg.code_size),
        "ts-code-dec",
        "ts-code-inc",
        Box::new(|t, cx| {
            t.settings.theme.code_size = (t.settings.theme.code_size - 1.0).clamp(MIN_CODE_SIZE, MAX_CODE_SIZE);
            t.apply_settings_change(cx);
        }),
        Box::new(|t, cx| {
            t.settings.theme.code_size = (t.settings.theme.code_size + 1.0).clamp(MIN_CODE_SIZE, MAX_CODE_SIZE);
            t.apply_settings_change(cx);
        }),
        cx,
    );

    let preset_buttons: Vec<_> = ThemePreset::ALL
        .into_iter()
        .map(|preset| {
            let active = cfg.preset == preset;
            div()
                .id(ElementId::Name(SharedString::from(format!(
                    "preset-{}",
                    preset.label()
                ))))
                .flex_1()
                .py(px(7.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(if active { theme.accent } else { theme.button_border })
                .bg(if active { theme.active_bg } else { theme.button_bg })
                .text_center()
                .text_size(px(12.5))
                .text_color(if active { theme.accent } else { theme.text })
                .cursor(CursorStyle::PointingHand)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings.theme.preset = preset;
                    this.settings.theme.reset_colors();
                    this.apply_settings_change(cx);
                }))
                .child(preset.label())
        })
        .collect();

    div()
        .id("markit-theme-backdrop")
        .occlude()
        .absolute()
        .inset_0()
        .bg(theme.modal_backdrop)
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
            this.theme_modal_open = false;
            cx.notify();
        }))
        .child(
            div()
                .id("markit-theme-card")
                .w(px(460.0))
                .p(px(22.0))
                .rounded(px(14.0))
                .bg(theme.modal_bg)
                .border_1()
                .border_color(theme.panel_border)
                .shadow_lg()
                .flex()
                .flex_col()
                .gap(px(14.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .text_size(px(16.0))
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(theme.strong)
                                .child("外观与设置"),
                        )
                        .child(
                            div()
                                .id("tm-close")
                                .px(px(8.0))
                                .py(px(2.0))
                                .rounded(px(5.0))
                                .cursor(CursorStyle::PointingHand)
                                .text_color(theme.muted)
                                .hover(|s| s.bg(theme.hover_bg))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.theme_modal_open = false;
                                    cx.notify();
                                }))
                                .child("×"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(8.0))
                        .children(preset_buttons),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(row_size)
                        .child(row_lh)
                        .child(row_gap)
                        .child(row_code),
                )
                .child(div().h(px(1.0)).bg(theme.line))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .justify_between()
                                .items_center()
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(theme.strong)
                                        .child("PDF 导出附加 CSS"),
                                )
                                .child(
                                    div()
                                        .id("tm-pdf-css-toggle")
                                        .px(px(10.0))
                                        .py(px(3.0))
                                        .rounded(px(5.0))
                                        .border_1()
                                        .border_color(if pdf_css_on {
                                            theme.accent
                                        } else {
                                            theme.button_border
                                        })
                                        .bg(if pdf_css_on {
                                            theme.active_bg
                                        } else {
                                            theme.button_bg
                                        })
                                        .text_size(px(12.0))
                                        .text_color(if pdf_css_on {
                                            theme.accent
                                        } else {
                                            theme.text
                                        })
                                        .cursor(CursorStyle::PointingHand)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.settings.pdf_custom_css_enabled =
                                                !this.settings.pdf_custom_css_enabled;
                                            this.apply_settings_change(cx);
                                        }))
                                        .child(if pdf_css_on { "已启用" } else { "已关闭" }),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(theme.muted)
                                .child("阅读界面使用上方结构化主题配置；custom.css 仅在「导出为 PDF」时原样注入。"),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .id("tm-open-css")
                                        .px(px(10.0))
                                        .py(px(4.0))
                                        .rounded(px(5.0))
                                        .border_1()
                                        .border_color(theme.button_border)
                                        .bg(theme.button_bg)
                                        .text_size(px(12.0))
                                        .text_color(theme.text)
                                        .cursor(CursorStyle::PointingHand)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.open_custom_css_file(cx);
                                        }))
                                        .child("打开 custom.css"),
                                )
                                .child(
                                    div()
                                        .id("tm-reload-css")
                                        .px(px(10.0))
                                        .py(px(4.0))
                                        .rounded(px(5.0))
                                        .border_1()
                                        .border_color(theme.button_border)
                                        .bg(theme.button_bg)
                                        .text_size(px(12.0))
                                        .text_color(theme.text)
                                        .cursor(CursorStyle::PointingHand)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.reload_custom_css_file(cx);
                                        }))
                                        .child("重新加载"),
                                ),
                        ),
                ),
        )
}

pub fn render_unsaved_modal(app: &MarkItApp, cx: &mut Context<MarkItApp>) -> impl IntoElement {
    let theme = &app.theme;
    let doc_name = app.document.name();
    let pending = app.pending_unsaved.clone().unwrap_or(PendingAction::Close);

    div()
        .id("markit-unsaved-backdrop")
        .occlude()
        .absolute()
        .inset_0()
        .bg(theme.modal_backdrop)
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .w(px(380.0))
                .p(px(22.0))
                .rounded(px(14.0))
                .bg(theme.modal_bg)
                .border_1()
                .border_color(theme.panel_border)
                .shadow_lg()
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(
                    div()
                        .text_size(px(16.0))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(theme.strong)
                        .child("有未保存的更改"),
                )
                .child(
                    div()
                        .text_size(px(13.5))
                        .text_color(theme.text)
                        .child(format!("是否保存对「{doc_name}」的更改？")),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_end()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("unsaved-cancel")
                                .px(px(12.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .border_1()
                                .border_color(theme.button_border)
                                .bg(theme.button_bg)
                                .text_size(px(13.0))
                                .text_color(theme.text)
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.pending_unsaved = None;
                                    cx.notify();
                                }))
                                .child("取消"),
                        )
                        .child(
                            div()
                                .id("unsaved-discard")
                                .px(px(12.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(gpui::rgba(0xfeeef2ff))
                                .text_size(px(13.0))
                                .text_color(theme.danger)
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.pending_unsaved = None;
                                    this.complete_pending_action(pending.clone(), window, cx);
                                }))
                                .child("不保存"),
                        )
                        .child(
                            div()
                                .id("unsaved-save")
                                .px(px(14.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(theme.accent)
                                .text_size(px(13.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(gpui::white())
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if let Some(pending) = this.pending_unsaved.take() {
                                        if this.document.is_open() {
                                            if this.save_document(cx) {
                                                this.complete_pending_action(pending, window, cx);
                                            }
                                        } else {
                                            this.request_save_as_dialog(window, cx, Some(pending));
                                        }
                                    }
                                }))
                                .child("保存"),
                        ),
                ),
        )
}

pub fn render_context_menu(
    app: &MarkItApp,
    menu: &ContextMenuState,
    window: &Window,
    cx: &mut Context<MarkItApp>,
) -> impl IntoElement {
    let theme = &app.theme;
    let vp = window.viewport_size();
    let x = f32::from(menu.position.x).min((f32::from(vp.width) - 180.0).max(8.0));
    let y = f32::from(menu.position.y).min((f32::from(vp.height) - 160.0).max(8.0));

    let menu_btn = |id: &'static str, label: &'static str| {
        div()
            .id(id)
            .w_full()
            .px(px(12.0))
            .py(px(6.0))
            .rounded(px(5.0))
            .text_size(px(12.5))
            .text_color(theme.text)
            .cursor(CursorStyle::PointingHand)
            .hover(|s| s.bg(theme.hover_bg))
            .child(label)
    };

    let mut box_div = div()
        .id("markit-context-menu")
        .occlude()
        .absolute()
        .left(px(x))
        .top(px(y))
        .w(px(168.0))
        .p(px(5.0))
        .rounded(px(8.0))
        .bg(theme.modal_bg)
        .border_1()
        .border_color(theme.panel_border)
        .shadow_lg()
        .flex()
        .flex_col()
        .gap(px(1.0))
        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
            this.context_menu = None;
            cx.notify();
        }));

    match &menu.kind {
        super::ContextMenuKind::Selection => {
            box_div = box_div.child(
                menu_btn("cm-copy-sel", "复制文字").on_click(cx.listener(|this, _, _, cx| {
                    this.copy_reader_selection(cx);
                    this.context_menu = None;
                    cx.notify();
                })),
            );
        }
        super::ContextMenuKind::Formula(tex) => {
            let tex_c = tex.clone();
            box_div = box_div
                .when(!app.selection.is_empty(), |d| {
                    d.child(menu_btn("cm-copy-sel-f", "复制选中内容").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.copy_reader_selection(cx);
                            this.context_menu = None;
                            cx.notify();
                        },
                    )))
                })
                .child(menu_btn("cm-copy-latex", "复制 LaTeX 源码").on_click(cx.listener(
                    move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(tex_c.clone()));
                        this.set_status("已复制 LaTeX 源码", false, cx);
                        this.context_menu = None;
                        cx.notify();
                    },
                )));
        }
        super::ContextMenuKind::Picture(pic, allow_preview) => {
            let p1 = pic.clone();
            let p2 = pic.clone();
            let p3 = pic.clone();
            let p4 = pic.clone();
            let locate = media::locate_label();
            box_div = box_div
                .when(*allow_preview, |d| {
                    d.child(menu_btn("cm-pic-prev", "查看大图").on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.open_lightbox(p1.clone(), cx);
                            this.context_menu = None;
                        },
                    )))
                })
                .child(menu_btn("cm-pic-copy", "复制图片").on_click(cx.listener(
                    move |this, _, _, cx| {
                        if let Err(err) = media::copy_picture(&p2, cx) {
                            this.set_status(err, true, cx);
                        } else {
                            this.set_status("已复制图片到剪贴板", false, cx);
                        }
                        this.context_menu = None;
                        cx.notify();
                    },
                )))
                .child(menu_btn("cm-pic-locate", locate).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.reveal_picture(p3.clone(), cx);
                        this.context_menu = None;
                        cx.notify();
                    },
                )))
                .child(menu_btn("cm-pic-open", "用默认应用打开").on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.open_picture_default(&p4, cx);
                        this.context_menu = None;
                        cx.notify();
                    },
                )));
        }
        super::ContextMenuKind::Editor => {
            box_div = box_div
                .child(menu_btn("cm-ed-cut", "剪切").on_click(cx.listener(|this, _, window, cx| {
                    this.editor.update(cx, |ed, cx| ed.cut_selection(window, cx));
                    this.context_menu = None;
                    cx.notify();
                })))
                .child(menu_btn("cm-ed-copy", "复制").on_click(cx.listener(|this, _, _, cx| {
                    this.editor.update(cx, |ed, cx| ed.copy_selection(cx));
                    this.context_menu = None;
                    cx.notify();
                })))
                .child(menu_btn("cm-ed-paste", "粘贴").on_click(cx.listener(|this, _, window, cx| {
                    this.editor.update(cx, |ed, cx| ed.paste_clipboard(window, cx));
                    this.context_menu = None;
                    cx.notify();
                })))
                .child(menu_btn("cm-ed-all", "全选").on_click(cx.listener(|this, _, _, cx| {
                    this.editor.update(cx, |ed, cx| ed.select_all_text(cx));
                    this.context_menu = None;
                    cx.notify();
                })));
        }
    }
    box_div
}
