use super::{ContextMenuState, FontSlot, MarkItApp, PendingAction, ThemePreviewTab, ViewMode, titlebar};
use crate::{
    assoc, media,
    settings::{MAX_CONTENT_WIDTH, MIN_CONTENT_WIDTH},
    syntax::{self, LineState},
    theme::{
        MAX_BODY_SIZE, MAX_LINE_HEIGHT, MAX_PARAGRAPH_GAP, MIN_BODY_SIZE, MIN_LINE_HEIGHT,
        MIN_PARAGRAPH_GAP, ResolvedTheme, ThemeConfig, ThemePreset,
    },
};
use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, Element, ElementId, ElementInputHandler,
    Entity, EntityInputHandler, FocusHandle, Focusable, Font, FontStyle, FontWeight,
    GlobalElementId, InspectorElementId, LayoutId, MouseButton, Pixels, Point, Render,
    SharedString, Style, StyledText, TextRun, UTF16Selection, Window, actions, div, list, point,
    prelude::*, px, relative, rgb, size, svg,
};
use std::ops::Range;

actions!(
    markit_find,
    [FindBackspace, FindEnter, FindEscape, FindSelectAll, FindPaste]
);

pub struct FindInput {
    pub focus_handle: FocusHandle,
    pub id: SharedString,
    pub placeholder: SharedString,
    pub full_width: bool,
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
        Self::new_with("markit-find-input", "查找…", false, cx)
    }

    pub fn new_with(
        id: impl Into<SharedString>,
        placeholder: impl Into<SharedString>,
        full_width: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            id: id.into(),
            placeholder: placeholder.into(),
            full_width,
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
        let (focus, text, placeholder, focused) = {
            let input = self.0.read(cx);
            (
                input.focus_handle.clone(),
                input.text.clone(),
                input.placeholder.clone(),
                input.focus_handle.is_focused(window),
            )
        };
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.0.clone()), cx);
        let display = if text.is_empty() {
            placeholder.to_string()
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
            .id(ElementId::Name(self.id.clone()))
            .when(self.full_width, |d| d.w_full())
            .when(!self.full_width, |d| d.w(px(190.0)))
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
    let recent_enabled = app.settings.recent_enabled;
    let recent = app.recent.paths.clone();
    let has_recent = !recent.is_empty();
    let vp_h = f32::from(window.viewport_size().height);
    let max_recent = (((vp_h - 190.0) / 40.0).floor() as usize).clamp(3, 10);
    let hover_bg = theme.hover_bg;
    let active_bg = theme.active_bg;
    let accent = theme.accent;
    let muted = theme.muted;
    let text_color = theme.text;
    let danger = theme.danger;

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
            .text_color(text_color)
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(hover_bg))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if *hovered && this.recent_submenu_open {
                    this.recent_submenu_open = false;
                    cx.notify();
                }
            }))
            .child(label)
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(muted)
                    .child(shortcut),
            )
    };

    let new_tab_key = if cfg!(target_os = "macos") { "⌘T" } else { "Ctrl+T" };
    let new_win_key = if cfg!(target_os = "macos") { "⌘N" } else { "Ctrl+N" };
    let open_key = if cfg!(target_os = "macos") { "⌘O" } else { "Ctrl+O" };
    let save_as_key = if cfg!(target_os = "macos") { "⇧⌘S" } else { "Ctrl+Shift+S" };
    let pdf_key = if cfg!(target_os = "macos") { "⇧⌘P" } else { "Ctrl+Shift+P" };

    let main_menu = div()
        .id("markit-file-menu")
        .w(px(230.0))
        .p(px(6.0))
        .rounded(px(10.0))
        .bg(theme.modal_bg)
        .border_1()
        .border_color(theme.panel_border)
        .shadow_lg()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(
            item("fm-new-tab", "新建标签页", new_tab_key).on_click(cx.listener(
                |this, _, window, cx| {
                    this.file_menu_open = false;
                    this.recent_submenu_open = false;
                    this.new_tab_in_window(window, cx);
                },
            )),
        )
        .child(
            item("fm-new-win", "新建窗口", new_win_key).on_click(cx.listener(
                |this, _, window, cx| {
                    this.file_menu_open = false;
                    this.recent_submenu_open = false;
                    this.request_new_document(window, cx);
                },
            )),
        )
        .child(
            item("fm-open", "打开…", open_key).on_click(cx.listener(|this, _, window, cx| {
                this.file_menu_open = false;
                this.recent_submenu_open = false;
                this.request_open_dialog(window, cx);
            })),
        )
        .child(
            div()
                .id("fm-recent-trigger")
                .w_full()
                .px(px(12.0))
                .py(px(6.0))
                .rounded(px(5.0))
                .flex()
                .flex_row()
                .justify_between()
                .items_center()
                .text_size(px(13.0))
                .bg(if app.recent_submenu_open {
                    active_bg
                } else {
                    gpui::transparent_black()
                })
                .text_color(if app.recent_submenu_open {
                    accent
                } else {
                    text_color
                })
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(hover_bg))
                .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                    if *hovered && !this.recent_submenu_open {
                        this.recent_submenu_open = true;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.recent_submenu_open = !this.recent_submenu_open;
                    cx.notify();
                }))
                .child(if recent_enabled {
                    "最近打开"
                } else {
                    "最近打开（已禁用）"
                })
                .child(
                    svg()
                        .data(titlebar::ICON_CHEVRON_RIGHT)
                        .w(px(14.3))
                        .h(px(14.3))
                        .text_color(if app.recent_submenu_open { accent } else { muted }),
                ),
        )
        .child(div().my(px(4.0)).h(px(1.0)).bg(theme.line))
        .child(
            item("fm-save-as", "另存为…", save_as_key).on_click(cx.listener(
                |this, _, window, cx| {
                    this.file_menu_open = false;
                    this.recent_submenu_open = false;
                    this.request_save_as_dialog(window, cx, None);
                },
            )),
        )
        .child(
            item("fm-pdf", "导出为 PDF…", pdf_key).on_click(cx.listener(
                |this, _, window, cx| {
                    this.file_menu_open = false;
                    this.recent_submenu_open = false;
                    this.request_export_pdf_dialog(window, cx);
                },
            )),
        );

    let mut wrap = div()
        .id("markit-file-menu-wrap")
        .occlude()
        .absolute()
        .left(px(10.0))
        .top(px(36.0))
        .flex()
        .flex_row()
        .items_start()
        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
            this.file_menu_open = false;
            this.recent_submenu_open = false;
            cx.notify();
        }))
        .child(main_menu);

    if app.recent_submenu_open {
        let entries: Vec<_> = if !recent_enabled {
            vec![
                div()
                    .px(px(12.0))
                    .py(px(8.0))
                    .text_size(px(12.0))
                    .text_color(muted)
                    .child("已禁用最近打开记录")
                    .into_any_element(),
            ]
        } else if recent.is_empty() {
            vec![
                div()
                    .px(px(12.0))
                    .py(px(8.0))
                    .text_size(px(12.0))
                    .text_color(muted)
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
                    let parent_dir = crate::document::short_parent_dir(&path, 2, 38);
                    let p_open = path.clone();
                    div()
                        .id(ElementId::Name(SharedString::from(format!("fm-rec-{ix}"))))
                        .w_full()
                        .px(px(10.0))
                        .py(px(4.5))
                        .rounded(px(5.0))
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .cursor(CursorStyle::PointingHand)
                        .hover(move |s| s.bg(hover_bg))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.file_menu_open = false;
                            this.recent_submenu_open = false;
                            this.request_open_path(p_open.clone(), window, cx);
                        }))
                        .child(
                            div()
                                .w_full()
                                .text_size(px(12.5))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(text_color)
                                .truncate()
                                .child(SharedString::from(file_name)),
                        )
                        .when(!parent_dir.is_empty(), |d| {
                            d.child(
                                div()
                                    .w_full()
                                    .text_size(px(11.0))
                                    .text_color(muted)
                                    .truncate()
                                    .child(SharedString::from(parent_dir)),
                            )
                        })
                        .into_any_element()
                })
                .collect()
        };

        let submenu = div().pl(px(4.0)).child(
            div()
                .id("markit-recent-submenu")
                .w(px(292.0))
                .p(px(6.0))
                .rounded(px(10.0))
                .bg(theme.modal_bg)
                .border_1()
                .border_color(theme.panel_border)
                .shadow_lg()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .children(entries)
                .child(div().my(px(4.0)).h(px(1.0)).bg(theme.line))
                .child(
                    div()
                        .id("fm-recent-clear")
                        .w_full()
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded(px(5.0))
                        .text_size(px(12.0))
                        .text_color(if has_recent { text_color } else { muted })
                        .when(has_recent, |d| {
                            d.cursor(CursorStyle::PointingHand)
                                .hover(move |s| s.bg(hover_bg))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.clear_recent_files(cx);
                                }))
                        })
                        .child("清空最近记录"),
                )
                .child(
                    div()
                        .id("fm-recent-toggle")
                        .w_full()
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded(px(5.0))
                        .text_size(px(12.0))
                        .text_color(if recent_enabled { danger } else { accent })
                        .cursor(CursorStyle::PointingHand)
                        .hover(move |s| s.bg(hover_bg))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_recent_enabled(cx);
                        }))
                        .child(if recent_enabled {
                            "禁用最近记录"
                        } else {
                            "启用最近记录"
                        }),
                ),
        );
        wrap = wrap.child(submenu);
    }

    wrap
}

/// Unified View Mode dropdown containing ONLY the 3 modes (swap button stays on titlebar).
pub fn render_mode_menu(app: &MarkItApp, cx: &mut Context<MarkItApp>) -> impl IntoElement {
    let theme = &app.theme;
    let cur = app.tab().mode;
    let right_off = if cfg!(target_os = "macos") {
        46.0
    } else if matches!(cur, ViewMode::Split) {
        187.0
    } else {
        154.0
    };
    let toggle_key = if cfg!(target_os = "macos") { "⌘E" } else { "Ctrl+E" };
    let split_key = if cfg!(target_os = "macos") {
        "⇧⌘E"
    } else {
        "Ctrl+Shift+E"
    };
    let hover_bg = theme.hover_bg;
    let active_bg = theme.active_bg;
    let accent = theme.accent;
    let text_color = theme.text;
    let muted = theme.muted;

    let row = |id: &'static str,
               icon: &'static [u8],
               label: &'static str,
               shortcut: &'static str,
               target: ViewMode| {
        let active = cur == target;
        let fg = if active { accent } else { text_color };
        div()
            .id(id)
            .w_full()
            .px(px(10.0))
            .py(px(6.5))
            .rounded(px(6.0))
            .flex()
            .flex_row()
            .justify_between()
            .items_center()
            .gap(px(12.0))
            .cursor(CursorStyle::PointingHand)
            .bg(if active {
                active_bg
            } else {
                gpui::transparent_black()
            })
            .hover(move |s| s.bg(hover_bg))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.mode_menu_open = false;
                this.set_view_mode(target, window, cx);
            }))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(svg().data(icon).w(px(15.4)).h(px(15.4)).text_color(fg))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(if active {
                                gpui::FontWeight::MEDIUM
                            } else {
                                gpui::FontWeight::NORMAL
                            })
                            .text_color(fg)
                            .child(label),
                    ),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(if active { accent } else { muted })
                    .child(shortcut),
            )
    };

    div()
        .id("markit-mode-menu")
        .occlude()
        .absolute()
        .right(px(right_off))
        .top(px(36.0))
        .w(px(196.0))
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
            this.mode_menu_open = false;
            cx.notify();
        }))
        .child(row(
            "mm-read",
            titlebar::ICON_MODE_READ,
            "阅读模式",
            toggle_key,
            ViewMode::Read,
        ))
        .child(row(
            "mm-edit",
            titlebar::ICON_MODE_EDIT,
            "源码编辑",
            toggle_key,
            ViewMode::Edit,
        ))
        .child(row(
            "mm-split",
            titlebar::ICON_MODE_SPLIT,
            "同步预览",
            split_key,
            ViewMode::Split,
        ))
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
        .right(px(if cfg!(target_os = "macos") {
            116.0
        } else if matches!(app.tab().mode, ViewMode::Split) {
            261.0
        } else {
            228.0
        }))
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
    let tab = app.tab();
    let count_text = if tab.search_matches.is_empty() {
        if tab.search_query.is_empty() {
            String::new()
        } else {
            "0 / 0".to_owned()
        }
    } else {
        format!("{} / {}", tab.search_index + 1, tab.search_matches.len())
    };
    let top_off = if app.tabs.len() >= 2 { 70.0 } else { 42.0 };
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
        .top(px(top_off))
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FontPickerRow {
    Section(&'static str),
    Option { family: String, label: String },
}

fn recommended_fonts(slot: FontSlot) -> &'static [&'static str] {
    match slot {
        FontSlot::Cjk => &[
            "Microsoft YaHei UI",
            "Microsoft YaHei",
            "PingFang SC",
            "Noto Sans SC",
            "Noto Sans CJK SC",
            "HarmonyOS Sans SC",
            "Source Han Sans SC",
            "SimSun",
            "FangSong",
            "KaiTi",
            "Hiragino Sans GB",
            "Songti SC",
            "Kaiti SC",
            "Heiti SC",
            "WenQuanYi Micro Hei",
        ],
        FontSlot::Latin => &[
            "Segoe UI",
            "Inter",
            "SF Pro Text",
            "Helvetica Neue",
            "Arial",
            "Calibri",
            "Georgia",
            "Times New Roman",
            "Verdana",
            "Roboto",
            "Ubuntu",
            "Cantarell",
            "DejaVu Sans",
        ],
        FontSlot::Mono => &[
            "Cascadia Code",
            "Cascadia Mono",
            "JetBrains Mono",
            "Fira Code",
            "Consolas",
            "SF Mono",
            "Menlo",
            "Monaco",
            "Source Code Pro",
            "DejaVu Sans Mono",
            "Ubuntu Mono",
            "Courier New",
        ],
    }
}

pub fn build_font_picker_rows(
    slot: FontSlot,
    installed: &[String],
    query: &str,
) -> Vec<FontPickerRow> {
    let q = query.trim().to_ascii_lowercase();
    let mut rows = Vec::new();
    let default_label = "跟随系统默认";

    if q.is_empty() {
        rows.push(FontPickerRow::Option {
            family: String::new(),
            label: default_label.to_owned(),
        });
        let mut recommended = Vec::new();
        for &rec in recommended_fonts(slot) {
            if let Some(found) = installed.iter().find(|name| name.eq_ignore_ascii_case(rec))
                && !recommended.iter().any(|existing: &String| existing == found)
            {
                recommended.push(found.clone());
            }
        }
        if !recommended.is_empty() {
            rows.push(FontPickerRow::Section("常用推荐"));
            for family in &recommended {
                rows.push(FontPickerRow::Option {
                    label: family.clone(),
                    family: family.clone(),
                });
            }
        }
        let others: Vec<&String> = installed
            .iter()
            .filter(|name| !recommended.iter().any(|rec| rec == *name))
            .collect();
        if !others.is_empty() {
            rows.push(FontPickerRow::Section("全部字体"));
            for family in others {
                rows.push(FontPickerRow::Option {
                    label: family.clone(),
                    family: family.clone(),
                });
            }
        }
    } else {
        if default_label.to_ascii_lowercase().contains(&q)
            || "default".contains(&q)
            || "system".contains(&q)
        {
            rows.push(FontPickerRow::Option {
                family: String::new(),
                label: default_label.to_owned(),
            });
        }
        for family in installed {
            if family.to_ascii_lowercase().contains(&q) {
                rows.push(FontPickerRow::Option {
                    label: family.clone(),
                    family: family.clone(),
                });
            }
        }
    }
    rows
}

fn slot_current_family(cfg: &ThemeConfig, slot: FontSlot) -> &str {
    match slot {
        FontSlot::Cjk => {
            if !cfg.cjk_font.trim().is_empty() {
                cfg.cjk_font.trim()
            } else if cfg.latin_font.trim().is_empty() {
                cfg.body_font.trim()
            } else {
                ""
            }
        }
        FontSlot::Latin => cfg.latin_font.trim(),
        FontSlot::Mono => cfg.mono_font.trim(),
    }
}

fn platform_label() -> &'static str {
    if cfg!(windows) {
        "Windows"
    } else if cfg!(target_os = "macos") {
        "macOS"
    } else {
        "Linux"
    }
}

fn render_preview_card(
    theme: &ResolvedTheme,
    tab: ThemePreviewTab,
) -> impl IntoElement {
    let body_norm = theme.body_font_spec(FontWeight::NORMAL, FontStyle::Normal);
    let body_bold = theme.body_font_spec(FontWeight::BOLD, FontStyle::Normal);
    let mono_norm = theme.mono_font_spec(FontWeight::NORMAL, FontStyle::Normal);
    let body_px = px(theme.body_size);
    let body_lh = px(theme.body_size * theme.line_height);
    let gap_px = px(theme.paragraph_gap);
    let code_px = px(theme.code_size);
    let code_lh = px(theme.code_size * 1.45);

    let body_el = match tab {
        ThemePreviewTab::Read => {
            let mut p1_text = String::new();
            let mut p1_runs = Vec::new();
            let mut push = |s: &str, font: Font, color: gpui::Hsla, bg: Option<gpui::Hsla>| {
                p1_text.push_str(s);
                p1_runs.push(TextRun {
                    len: s.len(),
                    font,
                    color,
                    background_color: bg,
                    underline: None,
                    strikethrough: None,
                });
            };
            push("中英数混排 0123456789，行内代码 ", body_norm.clone(), theme.text, None);
            push("theme.body_font", mono_norm.clone(), theme.code_text, Some(theme.code_bg));
            push(" 与 ", body_norm.clone(), theme.text, None);
            push("强调色链接", body_norm.clone(), theme.accent, None);
            push("。", body_norm.clone(), theme.text, None);

            div()
                .w_full()
                .flex()
                .flex_col()
                .child(
                    div()
                        .font(body_bold)
                        .text_size(px(theme.body_size * 1.25))
                        .line_height(px(theme.body_size * 1.25 * 1.25))
                        .text_color(theme.strong)
                        .mb(px(8.0))
                        .child("Markit 字体与排版示例"),
                )
                .child(
                    div()
                        .font(body_norm.clone())
                        .text_size(body_px)
                        .line_height(body_lh)
                        .mb(gap_px)
                        .child(StyledText::new(SharedString::from(p1_text)).with_runs(p1_runs)),
                )
                .child(
                    div()
                        .font(body_norm.clone())
                        .text_size(body_px)
                        .line_height(body_lh)
                        .text_color(theme.text)
                        .mb(gap_px)
                        .child("第二段正文用于直观感受段落间距与正文行高，切换上方参数实时重排。"),
                )
                .child(
                    div()
                        .w_full()
                        .bg(theme.quote_bg)
                        .border_l_4()
                        .border_color(theme.quote_border)
                        .rounded(px(5.0))
                        .px(px(10.0))
                        .py(px(5.0))
                        .mb(gap_px)
                        .font(body_norm)
                        .text_size(body_px)
                        .line_height(body_lh)
                        .text_color(theme.muted)
                        .child("引用块：简洁、清晰、专注阅读体验。"),
                )
                .child(
                    div()
                        .w_full()
                        .bg(theme.code_bg)
                        .border_1()
                        .border_color(theme.line)
                        .rounded(px(5.0))
                        .px(px(10.0))
                        .py(px(7.0))
                        .font(mono_norm)
                        .text_size(code_px)
                        .line_height(code_lh)
                        .text_color(theme.text)
                        .flex()
                        .flex_col()
                        .child("let delta = 0O1lI != === -> \"汉字\";")
                        .child("fn render(size: f32) -> bool { size >= 12.0 }"),
                )
                .into_any_element()
        }
        ThemePreviewTab::Source => {
            let lines = [
                "## Markit 字体与排版示例",
                "包含 **加粗**、*斜体*、`code` 与 $E = mc^2$",
                "> 引用：中文注释与 Latin 0O1lI",
                "```rust",
                "let ok = 0O1lI != === -> true; // 汉字",
            ];
            let mut state = LineState::Normal;
            let mut rendered = Vec::with_capacity(lines.len());
            for (idx, line) in lines.iter().enumerate() {
                let hl = syntax::highlight_line(line, state, &theme.syntax, &mono_norm);
                state = hl.end_state;
                rendered.push(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_start()
                        .child(
                            div()
                                .w(px(22.0))
                                .flex_shrink_0()
                                .pr(px(8.0))
                                .text_color(theme.muted)
                                .child(format!("{}", idx + 1)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    StyledText::new(SharedString::from((*line).to_owned()))
                                        .with_runs(hl.runs),
                                ),
                        ),
                );
            }
            div()
                .w_full()
                .font(mono_norm)
                .text_size(code_px)
                .line_height(code_lh)
                .flex()
                .flex_col()
                .children(rendered)
                .into_any_element()
        }
    };

    div()
        .id("tm-preview-scroll")
        .w_full()
        .h(px(228.0))
        .rounded(px(8.0))
        .bg(theme.paper_bg)
        .border_1()
        .border_color(theme.panel_border)
        .px(px(12.0))
        .py(px(10.0))
        .overflow_y_scroll()
        .child(body_el)
}

pub fn render_theme_modal(
    app: &MarkItApp,
    _window: &Window,
    cx: &mut Context<MarkItApp>,
) -> impl IntoElement {
    let theme = &app.theme;
    let cfg = &app.settings.theme;
    let pdf_css_on = app.settings.pdf_custom_css_enabled;
    let accent = theme.accent;
    let hover_bg = theme.hover_bg;
    let active_bg = theme.active_bg;
    let button_bg = theme.button_bg;
    let button_border = theme.button_border;
    let text_color = theme.text;
    let strong = theme.strong;
    let muted = theme.muted;

    let preset_cards: Vec<_> = ThemePreset::ALL
        .into_iter()
        .map(|preset| {
            let active = cfg.preset == preset;
            let preview = ThemeConfig {
                preset,
                ..Default::default()
            }
            .resolve();
            div()
                .id(ElementId::Name(SharedString::from(format!(
                    "preset-{}",
                    preset.label()
                ))))
                .flex_1()
                .p(px(5.0))
                .rounded(px(8.0))
                .border_color(if active { accent } else { button_border })
                .when(active, |d| d.border_2())
                .when(!active, |d| d.border_1())
                .bg(if active { active_bg } else { button_bg })
                .flex()
                .flex_col()
                .gap(px(5.0))
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.shadow_md().border_color(accent).mt(px(-2.0)).mb(px(2.0)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings.theme.preset = preset;
                    this.settings.theme.reset_colors();
                    this.apply_settings_change(cx);
                }))
                .child(
                    div()
                        .w_full()
                        .h(px(44.0))
                        .rounded(px(5.0))
                        .overflow_hidden()
                        .border_1()
                        .border_color(preview.panel_border)
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .w_full()
                                .h(px(10.0))
                                .px(px(4.5))
                                .bg(preview.titlebar_bg)
                                .border_b_1()
                                .border_color(preview.titlebar_border)
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(2.5))
                                .child(div().w(px(3.5)).h(px(3.5)).rounded_full().bg(rgb(0xf87171)))
                                .child(div().w(px(3.5)).h(px(3.5)).rounded_full().bg(rgb(0xfbbf24)))
                                .child(div().w(px(3.5)).h(px(3.5)).rounded_full().bg(rgb(0x34d399))),
                        )
                        .child(
                            div()
                                .flex_1()
                                .w_full()
                                .px(px(6.0))
                                .py(px(5.0))
                                .bg(preview.paper_bg)
                                .flex()
                                .flex_col()
                                .justify_center()
                                .gap(px(3.5))
                                .child(
                                    div()
                                        .w(relative(0.62))
                                        .h(px(4.0))
                                        .rounded(px(2.0))
                                        .bg(preview.accent),
                                )
                                .child(
                                    div()
                                        .w(relative(0.92))
                                        .h(px(2.5))
                                        .rounded(px(1.5))
                                        .bg(preview.muted),
                                )
                                .child(
                                    div()
                                        .w(relative(0.75))
                                        .h(px(2.5))
                                        .rounded(px(1.5))
                                        .bg(preview.line),
                                ),
                        ),
                )
                .child(
                    div()
                        .text_center()
                        .text_size(px(11.0))
                        .font_weight(if active {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if active { accent } else { text_color })
                        .child(preset.label()),
                )
        })
        .collect();

    let font_row = |id: &'static str, label: &'static str, slot: FontSlot| {
        let cur = slot_current_family(cfg, slot);
        let display = if cur.is_empty() {
            "跟随系统".to_owned()
        } else {
            cur.to_owned()
        };
        let is_open = app.open_font_picker == Some(slot);
        div()
            .w_full()
            .h(px(30.0))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .w(px(50.0))
                    .flex_shrink_0()
                    .text_size(px(12.0))
                    .text_color(muted)
                    .child(label),
            )
            .child(
                div()
                    .id(id)
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .px(px(8.0))
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(if is_open { accent } else { button_border })
                    .bg(if is_open { active_bg } else { button_bg })
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(4.0))
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.border_color(accent))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_font_picker_for(slot, window, cx);
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.0))
                            .text_color(if cur.is_empty() { muted } else { text_color })
                            .truncate()
                            .child(SharedString::from(display)),
                    )
                    .child(
                        svg()
                            .data(titlebar::ICON_CHEVRON_DOWN)
                            .w(px(11.0))
                            .h(px(11.0))
                            .flex_shrink_0()
                            .text_color(if is_open { accent } else { muted }),
                    ),
            )
    };

    let step_row = |label: &'static str,
                    value: String,
                    dec_id: &'static str,
                    inc_id: &'static str,
                    on_dec: Box<dyn Fn(&mut MarkItApp, &mut Context<MarkItApp>)>,
                    on_inc: Box<dyn Fn(&mut MarkItApp, &mut Context<MarkItApp>)>,
                    cx: &mut Context<MarkItApp>| {
        div()
            .w_full()
            .h(px(30.0))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .w(px(50.0))
                    .flex_shrink_0()
                    .text_size(px(12.0))
                    .text_color(muted)
                    .child(label),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(button_border)
                    .bg(button_bg)
                    .overflow_hidden()
                    .flex()
                    .flex_row()
                    .items_center()
                    .child(
                        div()
                            .id(dec_id)
                            .w(px(28.0))
                            .h_full()
                            .border_r_1()
                            .border_color(button_border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor(CursorStyle::PointingHand)
                            .text_color(text_color)
                            .hover(move |s| s.bg(hover_bg))
                            .on_click(cx.listener(move |this, _, _, cx| on_dec(this, cx)))
                            .child("−"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_center()
                            .text_size(px(12.0))
                            .text_color(text_color)
                            .child(SharedString::from(value)),
                    )
                    .child(
                        div()
                            .id(inc_id)
                            .w(px(28.0))
                            .h_full()
                            .border_l_1()
                            .border_color(button_border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor(CursorStyle::PointingHand)
                            .text_color(text_color)
                            .hover(move |s| s.bg(hover_bg))
                            .on_click(cx.listener(move |this, _, _, cx| on_inc(this, cx)))
                            .child("+"),
                    ),
            )
    };

    let f_cjk = font_row("font-cjk-btn", "中文字体", FontSlot::Cjk);
    let f_latin = font_row("font-latin-btn", "西文字体", FontSlot::Latin);
    let f_mono = font_row("font-mono-btn", "代码字体", FontSlot::Mono);

    let s_size = step_row(
        "正文字号",
        format!("{:.0} px", cfg.body_size),
        "ts-size-dec",
        "ts-size-inc",
        Box::new(|t, cx| {
            t.settings.theme.body_size =
                (t.settings.theme.body_size - 1.0).clamp(MIN_BODY_SIZE, MAX_BODY_SIZE);
            t.apply_settings_change(cx);
        }),
        Box::new(|t, cx| {
            t.settings.theme.body_size =
                (t.settings.theme.body_size + 1.0).clamp(MIN_BODY_SIZE, MAX_BODY_SIZE);
            t.apply_settings_change(cx);
        }),
        cx,
    );
    let s_lh = step_row(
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
    let s_gap = step_row(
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

    let preview_pill = |id: &'static str, label: &'static str, target: ThemePreviewTab| {
        let active = app.theme_preview_tab == target;
        div()
            .id(id)
            .px(px(9.0))
            .py(px(2.5))
            .rounded(px(4.5))
            .text_size(px(11.5))
            .cursor(CursorStyle::PointingHand)
            .bg(if active {
                active_bg
            } else {
                gpui::transparent_black()
            })
            .text_color(if active { accent } else { muted })
            .font_weight(if active {
                FontWeight::MEDIUM
            } else {
                FontWeight::NORMAL
            })
            .hover(move |s| s.bg(hover_bg))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.theme_preview_tab = target;
                cx.notify();
            }))
            .child(label)
    };

    let compact_btn = |id: &'static str, label: &'static str, is_accent: bool| {
        div()
            .id(id)
            .px(px(8.0))
            .py(px(3.0))
            .rounded(px(5.0))
            .border_1()
            .border_color(if is_accent { accent } else { button_border })
            .bg(if is_accent { active_bg } else { button_bg })
            .text_size(px(11.5))
            .text_color(if is_accent { accent } else { text_color })
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(hover_bg))
            .child(label)
    };

    let mut card = div()
        .id("markit-theme-card")
        .relative()
        .w(px(480.0))
        .px(px(18.0))
        .py(px(15.0))
        .rounded(px(14.0))
        .bg(theme.modal_bg)
        .border_1()
        .border_color(theme.panel_border)
        .shadow_lg()
        .flex()
        .flex_col()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        // Header
        .child(
            div()
                .flex()
                .flex_row()
                .justify_between()
                .items_center()
                .mb(px(12.0))
                .child(
                    div()
                        .text_size(px(15.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(strong)
                        .child("外观与设置"),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            compact_btn("tm-reset-defaults", "恢复默认", false).on_click(
                                cx.listener(|this, _, _, cx| this.reset_theme_defaults(cx)),
                            ),
                        )
                        .child(
                            div()
                                .id("tm-close")
                                .w(px(26.0))
                                .h(px(24.0))
                                .rounded(px(5.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor(CursorStyle::PointingHand)
                                .text_color(muted)
                                .hover(move |s| s.bg(hover_bg))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.theme_modal_open = false;
                                    this.open_font_picker = None;
                                    cx.notify();
                                }))
                                .child("×"),
                        ),
                ),
        )
        // Section 1: 外观
        .child(
            div()
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(strong)
                .mb(px(7.0))
                .child("外观"),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(8.0))
                .children(preset_cards),
        )
        // Section 2: 字体 (54%) + 字号 (46%), generous 19px gap from 外观
        .child(
            div()
                .mt(px(19.0))
                .flex()
                .flex_row()
                .gap(px(14.0))
                .child(
                    div()
                        .w(relative(0.54))
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .h(px(18.0))
                                .text_size(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(strong)
                                .child("字体"),
                        )
                        .child(f_cjk)
                        .child(f_latin)
                        .child(f_mono),
                )
                .child(
                    div()
                        .w(relative(0.46))
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .h(px(18.0))
                                .text_size(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(strong)
                                .child("字号"),
                        )
                        .child(s_size)
                        .child(s_lh)
                        .child(s_gap),
                ),
        )
        // Section 3: 预览
        .child(
            div()
                .mt(px(14.0))
                .mb(px(6.0))
                .flex()
                .flex_row()
                .justify_between()
                .items_center()
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(strong)
                        .child("预览"),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(4.0))
                        .child(preview_pill("tm-prev-read", "阅读", ThemePreviewTab::Read))
                        .child(preview_pill("tm-prev-src", "源码", ThemePreviewTab::Source)),
                ),
        )
        .child(render_preview_card(theme, app.theme_preview_tab))
        // Section 4: 底部精简两行
        .child(div().mt(px(12.0)).mb(px(10.0)).h(px(1.0)).bg(theme.line))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(strong)
                                .child("PDF 附加 CSS"),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(5.0))
                                .child(
                                    compact_btn(
                                        "tm-pdf-css-toggle",
                                        if pdf_css_on { "已启用" } else { "已关闭" },
                                        pdf_css_on,
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.settings.pdf_custom_css_enabled =
                                            !this.settings.pdf_custom_css_enabled;
                                        this.apply_settings_change(cx);
                                    })),
                                )
                                .child(compact_btn("tm-open-css", "打开", false).on_click(
                                    cx.listener(|this, _, _, cx| this.open_custom_css_file(cx)),
                                ))
                                .child(compact_btn("tm-reload-css", "重载", false).on_click(
                                    cx.listener(|this, _, _, cx| this.reload_custom_css_file(cx)),
                                ))
                                .child(compact_btn("tm-css-docs", "说明", false).on_click(
                                    |_, _, cx| {
                                        cx.open_url("https://github.com/wuxianzhi1002-droid/Markit/blob/main/docs/CUSTOM_CSS.md");
                                    },
                                )),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(strong)
                                        .child("文件关联"),
                                )
                                .child(
                                    div()
                                        .px(px(6.0))
                                        .py(px(1.5))
                                        .rounded(px(4.0))
                                        .bg(theme.code_bg)
                                        .text_size(px(10.5))
                                        .text_color(muted)
                                        .child(platform_label()),
                                ),
                        )
                        .child(
                            compact_btn(
                                "tm-assoc-btn",
                                assoc::platform_assoc_button_label(),
                                true,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.register_platform_associations(cx);
                            })),
                        ),
                ),
        );

    if let Some(slot) = app.open_font_picker {
        let installed = app.installed_fonts.clone().unwrap_or_default();
        let rows = std::rc::Rc::new(build_font_picker_rows(
            slot,
            &installed,
            &app.font_picker_query,
        ));
        let current = slot_current_family(cfg, slot).to_owned();
        let sample_text = match slot {
            FontSlot::Cjk => "Aa 汉",
            FontSlot::Latin => "Aa 123",
            FontSlot::Mono => "0O1l",
        };
        let top_y = match slot {
            FontSlot::Cjk => 242.0,
            FontSlot::Latin => 280.0,
            FontSlot::Mono => 318.0,
        };
        let view = cx.entity();
        let picker = div()
            .id("markit-font-picker")
            .occlude()
            .absolute()
            .left(px(76.0))
            .top(px(top_y))
            .w(px(286.0))
            .p(px(8.0))
            .rounded(px(10.0))
            .bg(theme.modal_bg)
            .border_1()
            .border_color(theme.panel_border)
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_font_picker(cx)))
            .child(app.font_search_input.clone())
            .child(if rows.is_empty() {
                div()
                    .h(px(60.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.0))
                    .text_color(muted)
                    .child("无匹配字体")
                    .into_any_element()
            } else {
                list(app.font_picker_list.clone(), move |ix, _window, _cx| {
                    let Some(row) = rows.get(ix) else {
                        return div().into_any_element();
                    };
                    match row {
                        FontPickerRow::Section(title) => div()
                            .w_full()
                            .px(px(8.0))
                            .pt(px(6.0))
                            .pb(px(2.0))
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(muted)
                            .child(*title)
                            .into_any_element(),
                        FontPickerRow::Option { family, label } => {
                            let is_active = if family.is_empty() {
                                current.is_empty()
                            } else {
                                current.eq_ignore_ascii_case(family)
                            };
                            let fam_click = family.clone();
                            let view_click = view.clone();
                            let sample_el = if family.is_empty() {
                                div()
                                    .text_size(px(11.5))
                                    .text_color(muted)
                                    .child(sample_text)
                            } else {
                                div()
                                    .font_family(SharedString::from(family.clone()))
                                    .text_size(px(12.0))
                                    .text_color(if is_active { accent } else { muted })
                                    .child(sample_text)
                            };
                            div()
                                .id(ElementId::Name(SharedString::from(format!("fp-opt-{ix}"))))
                                .w_full()
                                .h(px(28.0))
                                .px(px(8.0))
                                .rounded(px(5.0))
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .cursor(CursorStyle::PointingHand)
                                .bg(if is_active {
                                    active_bg
                                } else {
                                    gpui::transparent_black()
                                })
                                .hover(move |s| s.bg(hover_bg))
                                .on_click(move |_, _, cx| {
                                    let fam = fam_click.clone();
                                    view_click.update(cx, |this, cx| {
                                        this.select_font_for_slot(slot, fam, cx);
                                    });
                                })
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(px(12.0))
                                        .text_color(if is_active { accent } else { text_color })
                                        .truncate()
                                        .child(SharedString::from(label.clone())),
                                )
                                .child(sample_el.flex_shrink_0())
                                .into_any_element()
                        }
                    }
                })
                .w_full()
                .h(px(210.0))
                .into_any_element()
            });
        card = card.child(picker);
    }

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
            this.open_font_picker = None;
            cx.notify();
        }))
        .child(card)
}

pub fn render_unsaved_modal(app: &MarkItApp, cx: &mut Context<MarkItApp>) -> impl IntoElement {
    let theme = &app.theme;
    let doc_name = app.tab().document.name();
    let pending = app
        .pending_unsaved
        .clone()
        .unwrap_or(PendingAction::CloseWindow);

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
                                    this.complete_pending_action(
                                        pending.clone(),
                                        false,
                                        window,
                                        cx,
                                    );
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
                                        if this.tab().document.is_open() {
                                            if this.save_document(cx) {
                                                this.complete_pending_action(
                                                    pending, true, window, cx,
                                                );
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
                .when(!app.tab().selection.is_empty(), |d| {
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
        super::ContextMenuKind::Mermaid {
            image,
            svg_bytes,
            source,
            natural_size,
            allow_preview,
        } => {
            let img_c = image.clone();
            let bytes_c = svg_bytes.clone();
            let bytes_copy = svg_bytes.clone();
            let src_prev = source.clone();
            let src_copy = source.clone();
            let nat = *natural_size;
            box_div = box_div
                .when(*allow_preview, |d| {
                    d.child(menu_btn("cm-mmd-prev", "查看大图").on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.open_mermaid_lightbox(
                                img_c.clone(),
                                bytes_c.clone(),
                                src_prev.clone(),
                                nat,
                                cx,
                            );
                            this.context_menu = None;
                        },
                    )))
                })
                .child(menu_btn("cm-mmd-copy-img", "复制图片").on_click(cx.listener(
                    move |this, _, _, cx| {
                        media::copy_svg_bytes(&bytes_copy, cx);
                        this.set_status("已复制图表到剪贴板", false, cx);
                        this.context_menu = None;
                        cx.notify();
                    },
                )))
                .child(menu_btn("cm-mmd-copy-src", "复制 Mermaid 源码").on_click(cx.listener(
                    move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(src_copy.clone()));
                        this.set_status("已复制 Mermaid 源码", false, cx);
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
                    let ed = this.tab().editor.clone();
                    ed.update(cx, |ed, cx| ed.cut_selection(window, cx));
                    this.context_menu = None;
                    cx.notify();
                })))
                .child(menu_btn("cm-ed-copy", "复制").on_click(cx.listener(|this, _, _, cx| {
                    let ed = this.tab().editor.clone();
                    ed.update(cx, |ed, cx| ed.copy_selection(cx));
                    this.context_menu = None;
                    cx.notify();
                })))
                .child(menu_btn("cm-ed-paste", "粘贴").on_click(cx.listener(|this, _, window, cx| {
                    let ed = this.tab().editor.clone();
                    ed.update(cx, |ed, cx| ed.paste_clipboard(window, cx));
                    this.context_menu = None;
                    cx.notify();
                })))
                .child(menu_btn("cm-ed-all", "全选").on_click(cx.listener(|this, _, _, cx| {
                    let ed = this.tab().editor.clone();
                    ed.update(cx, |ed, cx| ed.select_all_text(cx));
                    this.context_menu = None;
                    cx.notify();
                })));
        }
    }
    box_div
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_picker_filters_recommended_and_search_queries() {
        let installed = vec![
            "Arial".to_owned(),
            "Consolas".to_owned(),
            "Custom Sans".to_owned(),
            "Microsoft YaHei".to_owned(),
            "SimSun".to_owned(),
        ];
        let cjk_rows = build_font_picker_rows(FontSlot::Cjk, &installed, "");
        assert_eq!(
            cjk_rows.first(),
            Some(&FontPickerRow::Option {
                family: String::new(),
                label: "跟随系统默认".to_owned(),
            })
        );
        assert!(cjk_rows.contains(&FontPickerRow::Section("常用推荐")));
        assert!(cjk_rows.contains(&FontPickerRow::Option {
            family: "Microsoft YaHei".to_owned(),
            label: "Microsoft YaHei".to_owned(),
        }));
        assert!(!cjk_rows.iter().any(|r| matches!(
            r,
            FontPickerRow::Option { family, .. } if family == "PingFang SC"
        )));

        let filtered = build_font_picker_rows(FontSlot::Mono, &installed, "conso");
        assert_eq!(
            filtered,
            vec![FontPickerRow::Option {
                family: "Consolas".to_owned(),
                label: "Consolas".to_owned(),
            }]
        );

        let sys_match = build_font_picker_rows(FontSlot::Latin, &installed, "default");
        assert_eq!(
            sys_match,
            vec![FontPickerRow::Option {
                family: String::new(),
                label: "跟随系统默认".to_owned(),
            }]
        );
    }
}
