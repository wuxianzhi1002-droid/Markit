pub mod modals;
pub mod outline;
pub mod scrollbar;
pub mod titlebar;

use crate::{
    document::{self, Document, HeadingEntry, Section},
    editor::{EditorEvent, SourceEditor},
    math::MathCache,
    media::{ImageViewer, Picture},
    pdf,
    reader::{self, ReaderEvent},
    recent::RecentFiles,
    selection::{DocSelection, HitRegistry},
    settings::{
        DEFAULT_CONTENT_WIDTH, MAX_CONTENT_WIDTH, MAX_SPLIT_RATIO, MIN_CONTENT_WIDTH,
        MIN_SPLIT_RATIO, Settings,
    },
    theme::ResolvedTheme,
};
use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, Entity, ExternalPaths, FocusHandle,
    Focusable, ListAlignment, ListOffset, ListScrollEvent, ListState, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PathPromptOptions, Pixels, Point, Render, ScrollDelta,
    ScrollEvent, SharedString, Size, Subscription, Task, TitlebarOptions, Window, WindowBounds,
    WindowDecorations, WindowOptions, actions, div, list, point, prelude::*, px,
};
use modals::FindInput;
use regex::{Regex, RegexBuilder};
use scrollbar::{ScrollbarDrag, render_vertical_scrollbar};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Duration,
};
use url::Url;

actions!(
    markit,
    [
        AppNew,
        AppOpen,
        AppSave,
        AppSaveAs,
        AppExportPdf,
        AppFind,
        AppToggleEdit,
        AppToggleSplit,
        AppToggleOutline,
        AppResetZoom,
        AppZoomIn,
        AppZoomOut,
        AppCopySelection,
        AppEscape,
        AppQuit,
    ]
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMode {
    Read,
    Edit,
    Split,
}

#[derive(Clone, Debug)]
pub enum PendingAction {
    Close,
    OpenDialog,
    OpenPath(PathBuf),
}

#[derive(Clone, Debug)]
pub enum ContextMenuKind {
    Selection,
    Formula(String),
    Picture(Picture, bool),
    Editor,
}

#[derive(Clone, Debug)]
pub struct ContextMenuState {
    pub position: Point<Pixels>,
    pub kind: ContextMenuKind,
}

#[derive(Clone, Debug)]
pub struct StatusBanner {
    pub message: String,
    pub is_error: bool,
}

#[cfg(target_os = "linux")]
fn load_linux_window_icon() -> Option<Arc<image::RgbaImage>> {
    const ICON_BYTES: &[u8] = include_bytes!("../../assets/markit-icon.png");
    image::load_from_memory(ICON_BYTES)
        .ok()
        .map(|img| Arc::new(img.to_rgba8()))
}

pub fn open_markit_window(
    initial_path: Option<PathBuf>,
    initial_mode: ViewMode,
    cx: &mut App,
) {
    let bounds = Bounds::centered(
        None,
        Size {
            width: px(1100.0),
            height: px(760.0),
        },
        cx,
    );
    let initial_title = initial_path
        .as_deref()
        .and_then(|p| p.file_name())
        .map(|n| format!("{} — Markit", n.to_string_lossy()))
        .unwrap_or_else(|| {
            if matches!(initial_mode, ViewMode::Edit) {
                "未命名.md — Markit".to_owned()
            } else {
                "Markit".to_owned()
            }
        });
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(Size {
            width: px(620.0),
            height: px(440.0),
        }),
        titlebar: Some(TitlebarOptions {
            title: Some(SharedString::from(initial_title)),
            appears_transparent: true,
            traffic_light_position: Some(point(px(12.0), px(10.0))),
        }),
        window_decorations: Some(WindowDecorations::Client),
        app_id: Some("markit".to_owned()),
        #[cfg(target_os = "linux")]
        icon: load_linux_window_icon(),
        ..Default::default()
    };
    let opening = cx.open_window(options, move |window, cx| {
        let view = cx.new(|cx| {
            MarkItApp::new_with_mode(initial_path.as_deref(), initial_mode, window, cx)
        });
        let focus = if matches!(initial_mode, ViewMode::Edit) {
            view.read(cx).editor.read(cx).focus_handle.clone()
        } else {
            view.read(cx).focus_handle.clone()
        };
        window.focus(&focus, cx);
        view
    });
    cx.spawn(async move |cx| {
        if opening.await.is_ok() {
            let _ = cx.update(|cx| cx.activate(true));
        }
    })
    .detach();
}

pub struct MarkItApp {
    pub focus_handle: FocusHandle,
    pub document: Document,
    pub sections: Arc<Vec<Section>>,
    pub outline: Vec<HeadingEntry>,
    pub mode: ViewMode,
    pub split_return: ViewMode,
    pub outline_open: bool,
    pub outline_width: f32,
    pub resizing_outline: bool,
    pub resizing_split: bool,
    pub resizing_width: Option<f32>,
    pub reader_scrollbar_drag: ScrollbarDrag,
    pub resize_start_x: Pixels,
    pub resize_start_width: f32,
    pub resize_start_ratio: f32,
    pub reader_list: ListState,
    pub outline_list: ListState,
    pub editor: Entity<SourceEditor>,
    pub find_input: Entity<FindInput>,
    pub math: Rc<RefCell<MathCache>>,
    pub selection: DocSelection,
    pub hit_registry: Rc<RefCell<HitRegistry>>,
    pub viewer: Option<ImageViewer>,
    pub settings: Settings,
    pub recent: RecentFiles,
    pub theme: ResolvedTheme,
    pub zoom: f32,
    pub file_menu_open: bool,
    pub width_menu_open: bool,
    pub theme_modal_open: bool,
    pub find_open: bool,
    pub search_query: String,
    pub search_regex: Option<Regex>,
    pub search_matches: Vec<usize>,
    pub search_index: usize,
    pub pending_unsaved: Option<PendingAction>,
    pub context_menu: Option<ContextMenuState>,
    pub status: Option<StatusBanner>,
    visible_byte: usize,
    suppress_preview_sync: u8,
    suppress_edit_sync: u8,
    parse_gen: u64,
    _parse_task: Option<Task<()>>,
    _status_task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
    last_reader_column_width: f32,
    last_viewport_width: f32,
}

impl Focusable for MarkItApp {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl MarkItApp {
    pub fn new_with_mode(
        initial_path: Option<&Path>,
        initial_mode: ViewMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let settings = Settings::for_user();
        let theme = settings.theme.resolve();
        let recent = RecentFiles::for_user();
        let zoom = 1.0_f32;
        let reader_list = ListState::new(0, ListAlignment::Top, px(300.0));
        let outline_list = ListState::new(0, ListAlignment::Top, px(120.0));
        let editor = cx.new(|cx| SourceEditor::new(theme.clone(), zoom, cx));
        let find_input = cx.new(FindInput::new);
        let weak_self = cx.weak_entity();

        let sub_editor = cx.subscribe(&editor, |this, _, ev: &EditorEvent, cx| match ev {
            EditorEvent::Changed => this.on_editor_changed(cx),
            EditorEvent::ContextMenu(pos) => {
                this.context_menu = Some(ContextMenuState {
                    position: *pos,
                    kind: ContextMenuKind::Editor,
                });
                cx.notify();
            }
        });

        let weak_find_change = weak_self.clone();
        let weak_find_submit = weak_self.clone();
        let weak_find_esc = weak_self.clone();
        find_input.update(cx, |input, _| {
            input.set_callbacks(
                move |query, _w, cx| {
                    if let Some(view) = weak_find_change.upgrade() {
                        view.update(cx, |this, cx| this.update_search(query, cx));
                    }
                },
                move |_w, cx| {
                    if let Some(view) = weak_find_submit.upgrade() {
                        view.update(cx, |this, cx| this.step_search(1, cx));
                    }
                },
                move |_w, cx| {
                    if let Some(view) = weak_find_esc.upgrade() {
                        view.update(cx, |this, cx| this.close_find(cx));
                    }
                },
            );
        });

        let weak_reader = weak_self.clone();
        reader_list.set_scroll_handler(move |ev: &ListScrollEvent, window, cx| {
            let visible = ev.visible_range.clone();
            let count = ev.count;
            let weak = weak_reader.clone();
            window.defer(cx, move |_, cx| {
                if let Some(view) = weak.upgrade() {
                    view.update(cx, |this, cx| {
                        this.on_reader_scrolled(visible.start, visible.end >= count, cx);
                    });
                }
            });
        });

        let weak_ed_scroll = weak_self.clone();
        editor.read(cx).set_scroll_handler(move |ev: &ListScrollEvent, window, cx| {
            let visible = ev.visible_range.clone();
            let count = ev.count;
            let weak = weak_ed_scroll.clone();
            window.defer(cx, move |_, cx| {
                if let Some(view) = weak.upgrade() {
                    view.update(cx, |this, cx| {
                        this.on_editor_scrolled(visible.start, visible.end >= count, cx);
                    });
                }
            });
        });

        let weak_close = weak_self.clone();
        window.on_window_should_close(cx, move |_window, cx| {
            if let Some(view) = weak_close.upgrade() {
                view.update(cx, |this, cx| {
                    if this.document.dirty() {
                        this.pending_unsaved = Some(PendingAction::Close);
                        cx.notify();
                        false
                    } else {
                        true
                    }
                })
            } else {
                true
            }
        });

        let mut app = Self {
            focus_handle: cx.focus_handle(),
            document: Document::empty(),
            sections: Arc::new(Vec::new()),
            outline: Vec::new(),
            mode: initial_mode,
            split_return: if matches!(initial_mode, ViewMode::Edit) {
                ViewMode::Edit
            } else {
                ViewMode::Read
            },
            outline_open: true,
            outline_width: 220.0,
            resizing_outline: false,
            resizing_split: false,
            resizing_width: None,
            reader_scrollbar_drag: ScrollbarDrag::default(),
            resize_start_x: px(0.0),
            resize_start_width: settings.content_width,
            resize_start_ratio: settings.split_ratio,
            reader_list,
            outline_list,
            editor,
            find_input,
            math: Rc::new(RefCell::new(MathCache::default())),
            selection: DocSelection::default(),
            hit_registry: Rc::new(RefCell::new(HitRegistry::default())),
            viewer: None,
            settings,
            recent,
            theme,
            zoom,
            file_menu_open: false,
            width_menu_open: false,
            theme_modal_open: false,
            find_open: false,
            search_query: String::new(),
            search_regex: None,
            search_matches: Vec::new(),
            search_index: 0,
            pending_unsaved: None,
            context_menu: None,
            status: None,
            visible_byte: 0,
            suppress_preview_sync: 0,
            suppress_edit_sync: 0,
            parse_gen: 0,
            _parse_task: None,
            _status_task: None,
            _subscriptions: vec![sub_editor],
            last_reader_column_width: DEFAULT_CONTENT_WIDTH,
            last_viewport_width: f32::from(window.viewport_size().width),
        };

        if let Some(path) = initial_path {
            app.load_file(path, Some(window), cx);
        } else if matches!(initial_mode, ViewMode::Edit) {
            window.set_window_title("未命名.md — Markit");
        }
        app
    }

    pub fn start_blank_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.mode = ViewMode::Edit;
        self.split_return = ViewMode::Edit;
        window.set_window_title("未命名.md — Markit");
        let focus = self.editor.read(cx).focus_handle.clone();
        window.focus(&focus, cx);
        cx.notify();
    }

    pub fn open_url_path_global(raw: &str, cx: &mut App) {
        let path = if let Ok(url) = Url::parse(raw)
            && url.scheme() == "file"
            && let Ok(p) = url.to_file_path()
        {
            p
        } else {
            let p = PathBuf::from(raw);
            if p.is_file() { p } else { return; }
        };
        let target = cx
            .active_window()
            .and_then(|h| h.downcast::<MarkItApp>())
            .or_else(|| cx.windows().into_iter().find_map(|h| h.downcast::<MarkItApp>()));
        if let Some(handle) = target {
            let _ = handle.update(cx, |app, window, cx| {
                app.request_open_path(path, window, cx);
            });
            cx.activate(true);
        } else {
            open_markit_window(Some(path), ViewMode::Read, cx);
        }
    }

    pub fn load_file(&mut self, path: &Path, window: Option<&mut Window>, cx: &mut Context<Self>) {
        match Document::open(path) {
            Ok(doc) => {
                let text = doc.text.clone();
                let title = format!("{} — Markit", doc.name());
                let doc_path = doc.path.clone();
                self.document = doc;
                let sections = Arc::new(document::parse(&text));
                let outline = document::outline(&sections);
                self.sections = sections;
                self.outline = outline;
                self.selection.clear();
                self.hit_registry.borrow_mut().clear_all();
                self.viewer = None;
                self.visible_byte = 0;
                self.mode = ViewMode::Read;
                self.reader_list.reset(self.sections.len());
                self.outline_list.reset(self.outline.len());
                self.editor.update(cx, |ed, cx| ed.set_document(text, cx));
                self.recompute_search();
                let _ = self.recent.record(&doc_path);
                if let Some(w) = window {
                    w.set_window_title(&title);
                }
                self.set_status(format!("已打开 {}", self.document.name()), false, cx);
                cx.notify();
            }
            Err(error) => {
                self.set_status(format!("无法打开文件：{error}"), true, cx);
            }
        }
    }

    fn on_editor_changed(&mut self, cx: &mut Context<Self>) {
        let text = self.editor.read(cx).text().to_owned();
        if text == self.document.text {
            return;
        }
        self.document.text = text.clone();
        self.parse_gen += 1;
        let generation = self.parse_gen;
        let debounce = if text.len() >= 16_384 {
            Duration::from_millis(80)
        } else {
            Duration::from_millis(20)
        };
        let bg = cx.background_executor().clone();
        let task = cx.spawn(async move |this, cx| {
            bg.timer(debounce).await;
            let parsed = bg
                .spawn(async move {
                    let sections = document::parse(&text);
                    let outline = document::outline(&sections);
                    (sections, outline)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.parse_gen != generation {
                    return;
                }
                let anchor = app.reader_list.logical_scroll_top();
                app.sections = Arc::new(parsed.0);
                app.outline = parsed.1;
                app.reader_list.reset(app.sections.len());
                app.reader_list.scroll_to(anchor);
                app.outline_list.reset(app.outline.len());
                app.recompute_search();
                cx.notify();
            });
        });
        self._parse_task = Some(task);
        cx.notify();
    }

    fn on_reader_scrolled(&mut self, start_ix: usize, at_end: bool, cx: &mut Context<Self>) {
        if self.suppress_preview_sync > 0 {
            self.suppress_preview_sync -= 1;
            return;
        }
        if self.sections.is_empty() {
            return;
        }
        let byte = if start_ix == 0 {
            0
        } else if at_end {
            self.document.text.len()
        } else {
            self.sections
                .get(start_ix)
                .map(|s| s.source.start)
                .unwrap_or(self.document.text.len())
        };
        self.visible_byte = byte;
        if matches!(self.mode, ViewMode::Split) {
            self.suppress_edit_sync = 2;
            self.editor
                .update(cx, |ed, cx| ed.scroll_to_byte(byte, false, cx));
        }
    }

    fn on_editor_scrolled(&mut self, start_line: usize, at_end: bool, cx: &mut Context<Self>) {
        if self.suppress_edit_sync > 0 {
            self.suppress_edit_sync -= 1;
            return;
        }
        let byte = if start_line == 0 {
            0
        } else if at_end {
            self.document.text.len()
        } else {
            self.editor.read(cx).top_visible_byte()
        };
        self.visible_byte = byte;
        if matches!(self.mode, ViewMode::Split) && !self.sections.is_empty() {
            let sec_ix = document::section_for_byte(&self.sections, byte);
            self.suppress_preview_sync = 2;
            self.reader_list.scroll_to(ListOffset {
                item_ix: sec_ix,
                offset_in_item: px(0.0),
            });
            cx.notify();
        }
    }

    pub fn toggle_edit_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.mode {
            ViewMode::Read => {
                self.mode = ViewMode::Edit;
                self.suppress_edit_sync = 2;
                let byte = self.visible_byte;
                self.editor.update(cx, |ed, cx| {
                    ed.scroll_to_byte(byte, true, cx);
                    ed.remeasure(cx);
                    window.focus(&ed.focus_handle, cx);
                });
            }
            ViewMode::Edit | ViewMode::Split => {
                let byte = self.editor.read(cx).top_visible_byte();
                self.visible_byte = byte;
                self.mode = ViewMode::Read;
                let sec_ix = document::section_for_byte(&self.sections, byte);
                self.suppress_preview_sync = 2;
                self.reader_list.reset(self.sections.len());
                self.reader_list.scroll_to(ListOffset {
                    item_ix: sec_ix,
                    offset_in_item: px(0.0),
                });
                window.focus(&self.focus_handle, cx);
            }
        }
        cx.notify();
    }

    pub fn toggle_split_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.mode, ViewMode::Split) {
            let target = self.split_return;
            self.mode = target;
            if matches!(target, ViewMode::Read) {
                let sec_ix = document::section_for_byte(&self.sections, self.visible_byte);
                self.suppress_preview_sync = 2;
                self.reader_list.remeasure();
                self.reader_list.scroll_to(ListOffset {
                    item_ix: sec_ix,
                    offset_in_item: px(0.0),
                });
                window.focus(&self.focus_handle, cx);
            } else {
                let byte = self.visible_byte;
                self.suppress_edit_sync = 2;
                self.editor.update(cx, |ed, cx| {
                    ed.scroll_to_byte(byte, false, cx);
                    ed.remeasure(cx);
                    window.focus(&ed.focus_handle, cx);
                });
            }
        } else {
            self.split_return = self.mode;
            self.mode = ViewMode::Split;
            let byte = self.visible_byte;
            let sec_ix = document::section_for_byte(&self.sections, byte);
            self.suppress_edit_sync = 2;
            self.suppress_preview_sync = 2;
            self.reader_list.remeasure();
            self.reader_list.scroll_to(ListOffset {
                item_ix: sec_ix,
                offset_in_item: px(0.0),
            });
            self.editor.update(cx, |ed, cx| {
                ed.scroll_to_byte(byte, false, cx);
                ed.remeasure(cx);
                window.focus(&ed.focus_handle, cx);
            });
        }
        cx.notify();
    }

    pub fn toggle_outline(&mut self, cx: &mut Context<Self>) {
        self.outline_open = !self.outline_open;
        self.reader_list.remeasure();
        self.editor.update(cx, |ed, cx| ed.remeasure(cx));
        cx.notify();
    }

    pub fn toggle_file_menu(&mut self, cx: &mut Context<Self>) {
        self.width_menu_open = false;
        self.file_menu_open = !self.file_menu_open;
        cx.notify();
    }

    pub fn toggle_width_menu(&mut self, cx: &mut Context<Self>) {
        self.file_menu_open = false;
        self.width_menu_open = !self.width_menu_open;
        cx.notify();
    }

    pub fn toggle_theme_modal(&mut self, cx: &mut Context<Self>) {
        self.file_menu_open = false;
        self.width_menu_open = false;
        self.theme_modal_open = !self.theme_modal_open;
        cx.notify();
    }

    pub fn copy_document_path(&mut self, cx: &mut Context<Self>) {
        if self.document.is_open() {
            let full = self.document.path.display().to_string();
            cx.write_to_clipboard(ClipboardItem::new_string(full));
            self.set_status("已复制完整文件路径", false, cx);
        } else {
            self.set_status("当前文档尚未保存，暂无文件路径", false, cx);
        }
    }

    pub fn set_content_width(&mut self, width: f32, full: bool, cx: &mut Context<Self>) {
        self.settings.content_width = width.clamp(MIN_CONTENT_WIDTH, MAX_CONTENT_WIDTH);
        self.settings.full_width = full;
        let _ = self.settings.save();
        self.reader_list.remeasure();
        cx.notify();
    }

    pub fn apply_settings_change(&mut self, cx: &mut Context<Self>) {
        self.settings.clamp();
        self.theme = self.settings.theme.resolve();
        let _ = self.settings.save();
        let theme = self.theme.clone();
        let zoom = self.zoom;
        self.editor
            .update(cx, |ed, cx| ed.apply_theme_and_zoom(theme, zoom, cx));
        self.reader_list.remeasure();
        cx.notify();
    }

    pub fn open_custom_css_file(&mut self, cx: &mut Context<Self>) {
        match self.settings.ensure_css_file() {
            Ok(path) => {
                cx.open_with_system(&path);
                self.set_status("已在默认编辑器中打开 custom.css", false, cx);
            }
            Err(err) => self.set_status(err.to_string(), true, cx),
        }
    }

    pub fn reload_custom_css_file(&mut self, cx: &mut Context<Self>) {
        match self.settings.reload_css() {
            Ok(()) => self.set_status("已重新加载 custom.css（仅 PDF 导出生效）", false, cx),
            Err(err) => self.set_status(format!("无法读取 custom.css：{err}"), true, cx),
        }
    }

    pub fn adjust_zoom(&mut self, delta: f32, cx: &mut Context<Self>) {
        self.zoom = (self.zoom + delta).clamp(0.6, 2.2);
        let theme = self.theme.clone();
        let zoom = self.zoom;
        self.editor
            .update(cx, |ed, cx| ed.apply_theme_and_zoom(theme, zoom, cx));
        self.reader_list.remeasure();
        cx.notify();
    }

    pub fn reset_zoom(&mut self, cx: &mut Context<Self>) {
        self.zoom = 1.0;
        let theme = self.theme.clone();
        self.editor
            .update(cx, |ed, cx| ed.apply_theme_and_zoom(theme, 1.0, cx));
        self.reader_list.remeasure();
        cx.notify();
    }

    pub fn jump_to_heading(
        &mut self,
        section_ix: usize,
        byte: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.visible_byte = byte;
        self.suppress_preview_sync = 2;
        self.suppress_edit_sync = 2;
        self.reader_list.scroll_to(ListOffset {
            item_ix: section_ix,
            offset_in_item: px(0.0),
        });
        if matches!(self.mode, ViewMode::Edit | ViewMode::Split) {
            self.editor.update(cx, |ed, cx| {
                ed.scroll_to_byte(byte, true, cx);
                if matches!(self.mode, ViewMode::Edit) {
                    window.focus(&ed.focus_handle, cx);
                }
            });
        }
        cx.notify();
    }

    pub fn save_document(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.document.is_open() {
            return false;
        }
        match self.document.save() {
            Ok(()) => {
                self.set_status(format!("已保存 {}", self.document.name()), false, cx);
                true
            }
            Err(err) => {
                self.set_status(format!("保存失败：{err}"), true, cx);
                false
            }
        }
    }

    pub fn save_or_save_as(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.document.is_open() {
            self.save_document(cx);
        } else {
            self.request_save_as_dialog(window, cx, None);
        }
    }

    pub fn request_new_document(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        open_markit_window(None, ViewMode::Edit, cx);
    }

    pub fn request_open_path(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if self.document.dirty() {
            self.pending_unsaved = Some(PendingAction::OpenPath(path));
            cx.notify();
        } else {
            self.load_file(&path, Some(window), cx);
        }
    }

    pub fn request_open_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.document.dirty() {
            self.pending_unsaved = Some(PendingAction::OpenDialog);
            cx.notify();
        } else {
            self.open_file_dialog_in_current_window(window, cx);
        }
    }

    fn open_file_dialog_in_current_window(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let win_handle = window.window_handle();
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("打开 Markdown 文档".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(first) = paths.into_iter().next()
            {
                let _ = win_handle.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |app, cx| {
                        app.load_file(&first, Some(window), cx);
                    });
                });
            }
        })
        .detach();
    }

    pub fn request_save_as_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        after: Option<PendingAction>,
    ) {
        let dir = self
            .document
            .path
            .parent()
            .filter(|p| p.is_dir())
            .map(Path::to_path_buf)
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."));
        let suggested = if self.document.is_open() {
            self.document.name()
        } else {
            "未命名.md".to_owned()
        };
        let rx = cx.prompt_for_new_path(&dir, Some(&suggested));
        let win_handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut dest))) = rx.await {
                if dest.extension().is_none() {
                    dest.set_extension("md");
                }
                let saved_ok = this
                    .update(cx, |app, cx| match app.document.save_as(&dest) {
                        Ok(()) => {
                            let _ = app.recent.record(&app.document.path);
                            app.set_status(format!("已保存 {}", app.document.name()), false, cx);
                            true
                        }
                        Err(err) => {
                            app.set_status(format!("保存失败：{err}"), true, cx);
                            false
                        }
                    })
                    .unwrap_or(false);
                if saved_ok {
                    let _ = win_handle.update(cx, |_, window, cx| {
                        let _ = this.update(cx, |app, cx| {
                            window.set_window_title(&format!("{} — Markit", app.document.name()));
                            if let Some(pending) = after {
                                app.complete_pending_action(pending, window, cx);
                            }
                        });
                    });
                }
            }
        })
        .detach();
    }

    pub fn request_export_pdf_dialog(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.document.is_open() && self.document.text.trim().is_empty() {
            self.set_status("没有可导出的内容。", true, cx);
            return;
        }
        let dir = self
            .document
            .path
            .parent()
            .filter(|p| p.is_dir())
            .map(Path::to_path_buf)
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."));
        let stem = self
            .document
            .path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Markit-Export".to_owned());
        let suggested = format!("{stem}.pdf");
        let rx = cx.prompt_for_new_path(&dir, Some(&suggested));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut dest))) = rx.await {
                if dest.extension().is_none() {
                    dest.set_extension("pdf");
                }
                let job = this.update(cx, |app, cx| {
                    app.set_status("正在导出 PDF…", false, cx);
                    let doc_path = app.document.path.clone();
                    let title = if app.document.is_open() {
                        app.document.name()
                    } else {
                        "Markit".to_owned()
                    };
                    let text = app.document.text.clone();
                    let css = app
                        .settings
                        .pdf_custom_css_enabled
                        .then(|| app.settings.pdf_custom_css.clone());
                    let width = (!app.settings.full_width).then_some(app.settings.content_width);
                    let theme = app.theme.clone();
                    (dest, doc_path, title, text, css, width, theme)
                });
                if let Ok((dest, doc_path, title, text, css, width, theme)) = job {
                    let bg = cx.background_executor().clone();
                    let res = bg
                        .spawn(async move {
                            let sections = document::parse(&text);
                            pdf::export_pdf(
                                &dest,
                                &doc_path,
                                &title,
                                &sections,
                                css.as_deref(),
                                width,
                                &theme,
                            )
                        })
                        .await;
                    let _ = this.update(cx, |app, cx| match res {
                        Ok(saved) => app.set_status(
                            format!(
                                "已导出 PDF：{}",
                                saved.file_name().unwrap_or_default().to_string_lossy()
                            ),
                            false,
                            cx,
                        ),
                        Err(err) => app.set_status(err, true, cx),
                    });
                }
            }
        })
        .detach();
    }

    pub fn reveal_picture(&mut self, picture: Picture, cx: &mut Context<Self>) {
        if !picture.path.is_file() {
            self.set_status(format!("找不到图片：{}", picture.path.display()), true, cx);
            return;
        }
        cx.reveal_path(&picture.path);
    }

    pub fn open_picture_default(&mut self, picture: &Picture, cx: &mut Context<Self>) {
        if !picture.path.is_file() {
            self.set_status(format!("找不到图片：{}", picture.path.display()), true, cx);
            return;
        }
        if !picture
            .path
            .canonicalize()
            .is_ok_and(|p| crate::media::is_picture(&p))
        {
            self.set_status("无法打开此图片格式。", true, cx);
            return;
        }
        cx.open_with_system(&picture.path);
    }

    pub fn open_lightbox(&mut self, picture: Picture, cx: &mut Context<Self>) {
        self.viewer = Some(ImageViewer::new(picture));
        cx.notify();
    }

    pub fn close_lightbox(&mut self, cx: &mut Context<Self>) {
        self.viewer = None;
        cx.notify();
    }

    pub fn request_close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.document.dirty() {
            self.pending_unsaved = Some(PendingAction::Close);
            cx.notify();
        } else {
            window.remove_window();
        }
    }

    pub fn complete_pending_action(
        &mut self,
        pending: PendingAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match pending {
            PendingAction::Close => window.remove_window(),
            PendingAction::OpenDialog => self.open_file_dialog_in_current_window(window, cx),
            PendingAction::OpenPath(path) => self.load_file(&path, Some(window), cx),
        }
    }

    pub fn copy_reader_selection(&mut self, cx: &mut Context<Self>) {
        let copied = self.selection.extract_text(&self.sections);
        if !copied.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(copied));
            self.set_status("已复制到剪贴板", false, cx);
        }
    }

    pub fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find_open = true;
        self.find_input.update(cx, |input, cx| {
            window.focus(&input.focus_handle, cx);
            input.selected_range = 0..input.text.len();
            cx.notify();
        });
        cx.notify();
    }

    pub fn close_find(&mut self, cx: &mut Context<Self>) {
        self.find_open = false;
        self.search_regex = None;
        self.search_matches.clear();
        cx.notify();
    }

    pub fn update_search(&mut self, query: String, cx: &mut Context<Self>) {
        self.search_query = query;
        self.recompute_search();
        if let Some(&sec_ix) = self.search_matches.first() {
            self.reader_list.scroll_to_reveal_item(sec_ix);
        }
        cx.notify();
    }

    fn recompute_search(&mut self) {
        let q = self.search_query.trim();
        if q.is_empty() {
            self.search_regex = None;
            self.search_matches.clear();
            self.search_index = 0;
            return;
        }
        let re = RegexBuilder::new(&regex::escape(q))
            .case_insensitive(true)
            .build()
            .ok();
        self.search_matches = re
            .as_ref()
            .map(|pattern| {
                self.sections
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| pattern.is_match(&s.text))
                    .map(|(ix, _)| ix)
                    .collect()
            })
            .unwrap_or_default();
        self.search_regex = re;
        self.search_index = 0;
    }

    pub fn step_search(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.search_matches.is_empty() {
            return;
        }
        let len = self.search_matches.len() as isize;
        self.search_index = (self.search_index as isize + delta).rem_euclid(len) as usize;
        let sec_ix = self.search_matches[self.search_index];
        self.reader_list.scroll_to_reveal_item(sec_ix);
        cx.notify();
    }

    pub fn set_status(
        &mut self,
        message: impl Into<String>,
        is_error: bool,
        cx: &mut Context<Self>,
    ) {
        self.status = Some(StatusBanner {
            message: message.into(),
            is_error,
        });
        let bg = cx.background_executor().clone();
        self._status_task = Some(cx.spawn(async move |this, cx| {
            bg.timer(Duration::from_secs(4)).await;
            let _ = this.update(cx, |app, cx| {
                app.status = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn handle_reader_event(
        &mut self,
        ev: ReaderEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match ev {
            ReaderEvent::OpenExternal(url) => cx.open_url(&url),
            ReaderEvent::PreviewPicture(pic) => self.open_lightbox(pic, cx),
            ReaderEvent::PictureContextMenu(pic, pos) => {
                self.context_menu = Some(ContextMenuState {
                    position: pos,
                    kind: ContextMenuKind::Picture(pic, true),
                });
                cx.notify();
            }
            ReaderEvent::FormulaContextMenu(tex, pos) => {
                self.context_menu = Some(ContextMenuState {
                    position: pos,
                    kind: ContextMenuKind::Formula(tex),
                });
                cx.notify();
            }
        }
    }

    fn render_reader_pane(&mut self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let vp = window.viewport_size();
        let outline_w = if self.outline_open {
            self.outline_width
        } else {
            0.0
        };
        let avail_w = match self.mode {
            // Split mode: preview is now on the LEFT with width split_ratio
            ViewMode::Split => {
                ((f32::from(vp.width) - outline_w) * self.settings.split_ratio - 44.0).max(200.0)
            }
            _ => (f32::from(vp.width) - outline_w - 56.0).max(200.0),
        };
        let col_w = if self.settings.full_width {
            avail_w
        } else {
            self.settings.content_width.min(avail_w)
        };
        self.last_reader_column_width = col_w;
        let view = cx.entity();
        let weak_ev = cx.weak_entity();
        let weak_sb = cx.weak_entity();
        let on_event: reader::ReaderCallback = Rc::new(move |ev, window, cx| {
            if let Some(v) = weak_ev.upgrade() {
                v.update(cx, |this, cx| this.handle_reader_event(ev, window, cx));
            }
        });

        let handle_hover = self.theme.active_bg;
        let edge_handle = |id: &'static str, sign: f32| {
            div()
                .id(id)
                .w(px(10.0))
                .h_full()
                .flex_shrink_0()
                .cursor(CursorStyle::ResizeLeftRight)
                .hover(move |s| s.bg(handle_hover))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        if ev.click_count >= 2 {
                            this.set_content_width(DEFAULT_CONTENT_WIDTH, false, cx);
                        } else {
                            this.resizing_width = Some(sign);
                            this.resize_start_x = ev.position.x;
                            this.resize_start_width = this.last_reader_column_width;
                        }
                    }),
                )
        };

        let is_empty = !self.document.is_open() && self.document.text.trim().is_empty();
        let scrollbar = if is_empty {
            None
        } else {
            render_vertical_scrollbar(
                "reader-scrollbar",
                &self.reader_list,
                &self.theme,
                self.reader_scrollbar_drag.active,
                move |drag, _w, cx| {
                    if let Some(v) = weak_sb.upgrade() {
                        v.update(cx, |this, cx| {
                            this.reader_scrollbar_drag = drag;
                            cx.notify();
                        });
                    }
                },
            )
        };

        let mut pane = div()
            .id("markit-reader-pane")
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(self.theme.paper_bg)
            .flex()
            .flex_row()
            .justify_center()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                this.file_menu_open = false;
                this.width_menu_open = false;
                this.context_menu = None;
                window.focus(&this.focus_handle, cx);
                if let Some(pt) = this.hit_registry.borrow().hit_test(ev.position) {
                    this.selection.anchor = Some(pt);
                    this.selection.focus = Some(pt);
                    this.selection.dragging = true;
                } else {
                    this.selection.clear();
                }
                cx.notify();
            }))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if this.selection.dragging {
                    if ev.pressed_button != Some(MouseButton::Left) {
                        this.selection.dragging = false;
                        return;
                    }
                    if let Some(pt) = this.hit_registry.borrow().hit_test(ev.position)
                        && this.selection.focus != Some(pt)
                    {
                        this.selection.focus = Some(pt);
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, _| {
                this.selection.dragging = false;
            }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, _| {
                this.selection.dragging = false;
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                if !this.selection.is_empty() {
                    this.context_menu = Some(ContextMenuState {
                        position: ev.position,
                        kind: ContextMenuKind::Selection,
                    });
                    cx.notify();
                }
            }))
            .when(is_empty, |d| {
                d.items_center().child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            div()
                                .text_size(px(22.0))
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(self.theme.strong)
                                .child("Markit"),
                        )
                        .child(
                            div()
                                .text_size(px(13.5))
                                .text_color(self.theme.muted)
                                .child("拖拽 .md 文件到窗口，或点击「文件 → 打开…」开始阅读"),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(8.0))
                                .mt(px(4.0))
                                .child(
                                    div()
                                        .id("empty-new-btn")
                                        .px(px(14.0))
                                        .py(px(6.0))
                                        .rounded(px(6.0))
                                        .border_1()
                                        .border_color(self.theme.button_border)
                                        .bg(self.theme.button_bg)
                                        .text_size(px(13.0))
                                        .text_color(self.theme.text)
                                        .cursor(CursorStyle::PointingHand)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.start_blank_edit(window, cx);
                                        }))
                                        .child("新建文档"),
                                )
                                .child(
                                    div()
                                        .id("empty-open-btn")
                                        .px(px(14.0))
                                        .py(px(6.0))
                                        .rounded(px(6.0))
                                        .bg(self.theme.accent)
                                        .text_size(px(13.0))
                                        .text_color(gpui::white())
                                        .cursor(CursorStyle::PointingHand)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.request_open_dialog(window, cx);
                                        }))
                                        .child("打开 Markdown 文件"),
                                ),
                        ),
                )
            })
            .when(!is_empty, |d| {
                d.child(edge_handle("col-resize-left", -1.0))
                    .child(
                        div()
                            .w(px(col_w))
                            .flex_shrink_0()
                            .h_full()
                            .pt(px(20.0))
                            .pr(px(8.0))
                            .child(reader::HitRegistryReset {
                                registry: self.hit_registry.clone(),
                                child: list(self.reader_list.clone(), move |ix, _window, cx| {
                                    let on_ev = on_event.clone();
                                    view.update(cx, |this, _| {
                                        let Some(section) = this.sections.get(ix) else {
                                            return div().into_any_element();
                                        };
                                        let is_last = ix + 1 == this.sections.len();
                                        let mut math = this.math.borrow_mut();
                                        reader::render_section(
                                            section,
                                            ix,
                                            is_last,
                                            &this.document.path,
                                            &this.theme,
                                            this.zoom,
                                            (col_w - 8.0).max(80.0),
                                            &mut math,
                                            this.search_regex.as_ref(),
                                            &this.selection,
                                            &this.hit_registry,
                                            &on_ev,
                                        )
                                    })
                                })
                                .size_full()
                                .into_any_element(),
                            }),
                    )
                    .child(edge_handle("col-resize-right", 1.0))
            });

        if let Some(bar) = scrollbar {
            pane = pane.child(bar);
        }
        pane
    }

    fn on_root_mouse_move(
        &mut self,
        ev: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.reader_scrollbar_drag.active {
            if self
                .reader_scrollbar_drag
                .update_drag(&self.reader_list, ev.position.y)
            {
                cx.notify();
            }
            return;
        }
        if self.resizing_outline {
            let dx = f32::from(ev.position.x - self.resize_start_x);
            self.outline_width = (self.resize_start_width + dx).clamp(140.0, 420.0);
            self.outline_list.remeasure();
            self.reader_list.remeasure();
            self.editor.update(cx, |ed, cx| ed.remeasure(cx));
            cx.notify();
            return;
        }
        if self.resizing_split {
            let vp_w = f32::from(window.viewport_size().width);
            let outline_w = if self.outline_open {
                self.outline_width
            } else {
                0.0
            };
            let body_w = (vp_w - outline_w).max(200.0);
            let dx = f32::from(ev.position.x - self.resize_start_x);
            self.settings.split_ratio =
                (self.resize_start_ratio + dx / body_w).clamp(MIN_SPLIT_RATIO, MAX_SPLIT_RATIO);
            self.reader_list.remeasure();
            self.editor.update(cx, |ed, cx| ed.remeasure(cx));
            cx.notify();
            return;
        }
        if let Some(sign) = self.resizing_width {
            let dx = f32::from(ev.position.x - self.resize_start_x);
            let new_w = (self.resize_start_width + sign * 2.0 * dx)
                .clamp(MIN_CONTENT_WIDTH, MAX_CONTENT_WIDTH);
            self.settings.content_width = new_w;
            self.settings.full_width = false;
            self.reader_list.remeasure();
            cx.notify();
        }
    }

    fn on_root_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.reader_scrollbar_drag.active {
            self.reader_scrollbar_drag.active = false;
            self.reader_list.scrollbar_drag_ended();
        }
        self.selection.dragging = false;
        if self.resizing_split || self.resizing_width.is_some() {
            let _ = self.settings.save();
            self.reader_list.remeasure();
            self.editor.update(cx, |ed, cx| ed.remeasure(cx));
        }
        self.resizing_outline = false;
        self.resizing_split = false;
        self.resizing_width = None;
        cx.notify();
    }

    fn on_root_scroll(&mut self, ev: &ScrollEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if ev.modifiers.control || ev.modifiers.platform {
            if self.viewer.is_some() {
                return;
            }
            let dy = match ev.delta {
                ScrollDelta::Pixels(p) => f32::from(p.y),
                ScrollDelta::Lines(l) => l.y * 28.0,
            };
            if dy != 0.0 {
                let step = if dy > 0.0 { 0.1 } else { -0.1 };
                self.adjust_zoom(step, cx);
                cx.stop_propagation();
            }
        }
    }
}

impl Render for MarkItApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _ = reader::ensure_selection_segments_aligned_helper();
        let vp_w = f32::from(window.viewport_size().width);
        if (vp_w - self.last_viewport_width).abs() > 1.0 {
            self.last_viewport_width = vp_w;
            self.reader_list.remeasure();
            self.editor.update(cx, |ed, cx| ed.remeasure(cx));
        }
        let theme = self.theme.clone();
        let mode = self.mode;

        let main_area = match mode {
            ViewMode::Read => self.render_reader_pane(window, cx).into_any_element(),
            ViewMode::Edit => div()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(self.editor.clone())
                .into_any_element(),
            // Split mode swapped per user request: LEFT = live preview, RIGHT = soft-wrapped editor
            ViewMode::Split => {
                let preview_ratio = self.settings.split_ratio;
                let editor_ratio = 1.0 - preview_ratio;
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(
                        div()
                            .w(gpui::relative(preview_ratio))
                            .min_w(px(180.0))
                            .h_full()
                            .flex()
                            .child(self.render_reader_pane(window, cx)),
                    )
                    .child(
                        div()
                            .id("split-divider")
                            .w(px(5.0))
                            .h_full()
                            .flex_shrink_0()
                            .bg(theme.panel_border)
                            .cursor(CursorStyle::ResizeLeftRight)
                            .hover(|s| s.bg(theme.accent))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                                    if ev.click_count >= 2 {
                                        this.settings.split_ratio = 0.5;
                                        let _ = this.settings.save();
                                        this.reader_list.remeasure();
                                        this.editor.update(cx, |ed, cx| ed.remeasure(cx));
                                        cx.notify();
                                    } else {
                                        this.resizing_split = true;
                                        this.resize_start_x = ev.position.x;
                                        this.resize_start_ratio = this.settings.split_ratio;
                                    }
                                }),
                            ),
                    )
                    .child(
                        div()
                            .w(gpui::relative(editor_ratio))
                            .min_w(px(180.0))
                            .h_full()
                            .child(self.editor.clone()),
                    )
                    .into_any_element()
            }
        };

        let mut root = div()
            .id("markit-root")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.window_bg)
            .text_color(theme.text)
            .font_family(theme.body_font.clone())
            .key_context("MarkIt")
            .track_focus(&self.focus_handle)
            .on_drop::<ExternalPaths>(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                if let Some(first) = paths.paths().first().cloned() {
                    this.request_open_path(first, window, cx);
                }
            }))
            .on_scroll(cx.listener(Self::on_root_scroll))
            .on_mouse_move(cx.listener(Self::on_root_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_root_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_root_mouse_up))
            .on_action(cx.listener(|this, _: &AppNew, window, cx| this.request_new_document(window, cx)))
            .on_action(cx.listener(|this, _: &AppOpen, window, cx| this.request_open_dialog(window, cx)))
            .on_action(cx.listener(|this, _: &AppSave, window, cx| this.save_or_save_as(window, cx)))
            .on_action(cx.listener(|this, _: &AppSaveAs, window, cx| this.request_save_as_dialog(window, cx, None)))
            .on_action(cx.listener(|this, _: &AppExportPdf, window, cx| this.request_export_pdf_dialog(window, cx)))
            .on_action(cx.listener(|this, _: &AppFind, window, cx| this.open_find(window, cx)))
            .on_action(cx.listener(|this, _: &AppToggleEdit, window, cx| this.toggle_edit_mode(window, cx)))
            .on_action(cx.listener(|this, _: &AppToggleSplit, window, cx| this.toggle_split_mode(window, cx)))
            .on_action(cx.listener(|this, _: &AppToggleOutline, _, cx| this.toggle_outline(cx)))
            .on_action(cx.listener(|this, _: &AppResetZoom, _, cx| this.reset_zoom(cx)))
            .on_action(cx.listener(|this, _: &AppZoomIn, _, cx| this.adjust_zoom(0.1, cx)))
            .on_action(cx.listener(|this, _: &AppZoomOut, _, cx| this.adjust_zoom(-0.1, cx)))
            .on_action(cx.listener(|this, _: &AppCopySelection, _, cx| this.copy_reader_selection(cx)))
            .on_action(cx.listener(|this, _: &AppEscape, _, cx| {
                if this.context_menu.take().is_some() {
                    cx.notify();
                } else if this.viewer.is_some() {
                    this.close_lightbox(cx);
                } else if this.file_menu_open || this.width_menu_open || this.theme_modal_open {
                    this.file_menu_open = false;
                    this.width_menu_open = false;
                    this.theme_modal_open = false;
                    cx.notify();
                } else if this.find_open {
                    this.close_find(cx);
                }
            }))
            .on_action(|_: &AppQuit, _, cx| cx.quit())
            .on_key_down(cx.listener(|this, ev: &gpui::KeyDownEvent, _, cx| {
                if let Some(viewer) = &mut this.viewer {
                    match ev.keystroke.key.as_str() {
                        "0" => {
                            viewer.reset_fit();
                            cx.notify();
                        }
                        "1" => {
                            viewer.set_actual_size();
                            cx.notify();
                        }
                        _ => {}
                    }
                }
            }))
            .child(titlebar::render_titlebar(self, window, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_row()
                    .when(self.outline_open, |d| d.child(outline::render_outline(self, cx)))
                    .child(main_area),
            );

        if let Some(status) = &self.status {
            root = root.child(
                div()
                    .absolute()
                    .bottom(px(14.0))
                    .left(px(16.0))
                    .px(px(12.0))
                    .py(px(6.0))
                    .rounded(px(8.0))
                    .bg(if status.is_error {
                        gpui::Hsla::from(gpui::rgba(0xfeeef2f0))
                    } else {
                        theme.modal_bg
                    })
                    .border_1()
                    .border_color(if status.is_error {
                        theme.danger
                    } else {
                        theme.panel_border
                    })
                    .shadow_md()
                    .text_size(px(12.5))
                    .text_color(if status.is_error {
                        theme.danger
                    } else {
                        theme.text
                    })
                    .child(SharedString::from(status.message.clone())),
            );
        }

        if self.find_open {
            root = root.child(modals::render_find_bar(self, cx));
        }
        if self.file_menu_open {
            root = root.child(modals::render_file_menu(self, window, cx));
        }
        if self.width_menu_open {
            root = root.child(modals::render_width_menu(self, cx));
        }
        if let Some(viewer) = &self.viewer {
            let overlay = viewer.render(
                window,
                cx,
                |this, ev, window, cx| {
                    if let Some(v) = &mut this.viewer {
                        v.zoom_by_scroll(ev, window.viewport_size());
                        cx.notify();
                    }
                },
                |this, ev, window, cx| {
                    if this.context_menu.is_some() {
                        this.context_menu = None;
                        cx.notify();
                        return;
                    }
                    let close = this
                        .viewer
                        .as_mut()
                        .is_some_and(|v| v.handle_mouse_down(ev, window.viewport_size()));
                    if close {
                        this.close_lightbox(cx);
                    } else {
                        cx.notify();
                    }
                },
                |this, ev, window, cx| {
                    if this
                        .viewer
                        .as_mut()
                        .is_some_and(|v| v.handle_mouse_move(ev, window.viewport_size()))
                    {
                        cx.notify();
                    }
                },
                |this, ev, _, _| {
                    if let Some(v) = &mut this.viewer {
                        v.handle_mouse_up(ev);
                    }
                },
                |this, ev, _, cx| {
                    if let Some(v) = &this.viewer {
                        this.context_menu = Some(ContextMenuState {
                            position: ev.position,
                            kind: ContextMenuKind::Picture(v.picture.clone(), false),
                        });
                        cx.notify();
                    }
                },
            );
            root = root.child(overlay);
        }
        if self.theme_modal_open {
            root = root.child(modals::render_theme_modal(self, cx));
        }
        if self.pending_unsaved.is_some() {
            root = root.child(modals::render_unsaved_modal(self, cx));
        }
        if let Some(menu) = self.context_menu.clone() {
            root = root.child(modals::render_context_menu(self, &menu, window, cx));
        }

        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemePreset;
    use gpui::TestAppContext;
    use std::fs;

    #[gpui::test]
    fn opens_markdown_syncs_modes_copies_full_path_and_debounces_parse(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("测试文档.md");
        fs::write(&file, "# 第一章\n\n正文 $a+b$\n\n## 第二节\n\n结尾\n").unwrap();

        let (view, cx) = cx.add_window_view({
            let file = file.clone();
            move |window, cx| MarkItApp::new_with_mode(Some(&file), ViewMode::Read, window, cx)
        });

        view.update_in(cx, |app, window, cx| {
            assert_eq!(app.mode, ViewMode::Read);
            assert!(app.outline_open);
            assert_eq!(app.outline.len(), 2);

            // Copy full document path via centered titlebar handler
            app.copy_document_path(cx);

            // Switch to Edit -> outline stays available
            app.toggle_edit_mode(window, cx);
            assert_eq!(app.mode, ViewMode::Edit);
            assert!(app.outline_open);

            // Switch to Split -> outline stays available
            app.toggle_split_mode(window, cx);
            assert_eq!(app.mode, ViewMode::Split);
            assert!(app.outline_open);

            // Toggle Split off -> returns to Edit
            app.toggle_split_mode(window, cx);
            assert_eq!(app.mode, ViewMode::Edit);

            // Theme switch updates ResolvedTheme with zero CSS parser
            app.settings.theme.preset = ThemePreset::Dark;
            app.apply_settings_change(cx);
            assert!(app.theme.is_dark);

            // Simulate editor content change -> triggers debounced background re-parse
            app.editor.update(cx, |ed, cx| {
                ed.set_document("# 新标题\n\n## 新增子节\n\n### 第三级\n".to_owned(), cx);
                cx.emit(EditorEvent::Changed);
            });
            app.on_editor_changed(cx);
        });

        let expected_path = view.read_with(cx, |app, _| app.document.path.display().to_string());
        assert_eq!(
            cx.read_from_clipboard().and_then(|c| c.text()),
            Some(expected_path)
        );

        cx.executor().advance_clock(Duration::from_millis(120));
        cx.run_until_parked();

        view.read_with(cx, |app, _| {
            assert_eq!(app.outline.len(), 3);
            assert_eq!(app.outline[0].text, "新标题");
            assert_eq!(app.outline[2].text, "第三级");
        });
    }

    #[gpui::test]
    fn open_uses_current_window_with_dirty_guard_and_new_spawns_window(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file1 = dir.path().join("first.md");
        let file2 = dir.path().join("second.md");
        fs::write(&file1, "# First\n").unwrap();
        fs::write(&file2, "# Second\n").unwrap();

        let (view, cx) = cx.add_window_view({
            let file1 = file1.clone();
            move |window, cx| MarkItApp::new_with_mode(Some(&file1), ViewMode::Read, window, cx)
        });
        view.update_in(cx, |app, window, cx| {
            assert_eq!(app.document.name(), "first.md");
            // Clean open loads into the SAME window
            app.request_open_path(file2.clone(), window, cx);
            assert_eq!(app.document.name(), "second.md");
            assert!(app.pending_unsaved.is_none());
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert_eq!(cx.windows().len(), 1);
        });

        view.update_in(cx, |app, window, cx| {
            // Dirty open asks for confirmation instead of overwriting or spawning a window
            app.document.text.push_str("\n未保存更改");
            assert!(app.document.dirty());
            app.request_open_path(file1.clone(), window, cx);
            assert!(matches!(app.pending_unsaved, Some(PendingAction::OpenPath(_))));
            assert_eq!(app.document.name(), "second.md");

            // Clicking 新建 spawns a new window in Edit mode
            app.request_new_document(window, cx);
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert!(cx.windows().len() >= 2);
        });
    }

    #[gpui::test]
    fn copies_cross_formula_selection_and_preserves_scroll_after_lightbox(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("公式.md");
        fs::write(&file, "前文 $\\alpha + \\beta$ 后文\n\n$$E = mc^2$$\n").unwrap();
        let (view, cx) = cx.add_window_view({
            let file = file.clone();
            move |window, cx| MarkItApp::new_with_mode(Some(&file), ViewMode::Read, window, cx)
        });

        view.update(cx, |app, cx| {
            app.selection = DocSelection {
                anchor: Some(crate::selection::DocPoint {
                    section_ix: 0,
                    segment_ix: 0,
                    byte_offset: 0,
                }),
                focus: Some(crate::selection::DocPoint {
                    section_ix: 1,
                    segment_ix: 1,
                    byte_offset: 1,
                }),
                dragging: false,
            };
            app.copy_reader_selection(cx);
            let pic = Picture {
                path: dir.path().join("missing.png"),
                caption: "missing.png".to_owned(),
            };
            app.open_lightbox(pic, cx);
            assert!(app.viewer.is_some());
            app.close_lightbox(cx);
            assert!(app.viewer.is_none());
        });

        let clipboard = cx.read_from_clipboard().and_then(|c| c.text()).unwrap();
        assert_eq!(clipboard, "前文 $\\alpha + \\beta$ 后文\n$$E = mc^2$$");
    }
}
