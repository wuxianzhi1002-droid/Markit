pub mod modals;
pub mod outline;
pub mod scrollbar;
pub mod titlebar;

use crate::{
    assoc,
    document::{self, Document, HeadingEntry, Section},
    editor::{EditorEvent, SourceEditor},
    math::MathCache,
    media::{ImageViewer, LightboxSource, Picture},
    mermaid::MermaidCache,
    pdf,
    reader::{self, ReaderEvent},
    recent::RecentFiles,
    selection::{DocSelection, HitRegistry},
    settings::{
        DEFAULT_CONTENT_WIDTH, MAX_CONTENT_WIDTH, MAX_SPLIT_RATIO, MIN_CONTENT_WIDTH,
        MIN_SPLIT_RATIO, Settings,
    },
    theme::{ResolvedTheme, ThemeConfig},
};
use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, Entity, ExternalPaths, FocusHandle,
    Focusable, FontStyle, FontWeight, Image, ListAlignment, ListOffset, ListScrollEvent,
    ListState, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathPromptOptions,
    Pixels, Point, Render, ScrollDelta, ScrollEvent, SharedString, Size, Subscription, Task,
    TitlebarOptions, Window, WindowBounds, WindowDecorations, WindowOptions, actions, div, list,
    point, prelude::*, px,
};
use modals::FindInput;
use regex::{Regex, RegexBuilder};
use scrollbar::{ScrollbarDrag, render_vertical_scrollbar};
use std::{
    cell::RefCell,
    collections::HashSet,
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
        AppNewTab,
        AppCloseTab,
        AppNextTab,
        AppPrevTab,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontSlot {
    Cjk,
    Latin,
    Mono,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemePreviewTab {
    #[default]
    Read,
    Source,
}

#[derive(Clone, Debug)]
pub enum PendingAction {
    CloseWindow,
    CloseTab(u64),
}

#[derive(Clone)]
pub enum ContextMenuKind {
    Selection,
    Formula(String),
    Picture(Picture, bool),
    Mermaid {
        image: Arc<Image>,
        svg_bytes: Arc<[u8]>,
        source: String,
        natural_size: (f32, f32),
        allow_preview: bool,
    },
    Editor,
}

#[derive(Clone)]
pub struct ContextMenuState {
    pub position: Point<Pixels>,
    pub kind: ContextMenuKind,
}

#[derive(Clone, Debug)]
pub struct StatusBanner {
    pub message: String,
    pub is_error: bool,
}

pub struct TabState {
    pub id: u64,
    pub document: Document,
    pub sections: Arc<Vec<Section>>,
    pub outline: Vec<HeadingEntry>,
    pub mode: ViewMode,
    pub split_return: ViewMode,
    pub reader_list: ListState,
    pub outline_list: ListState,
    pub editor: Entity<SourceEditor>,
    pub selection: DocSelection,
    pub hit_registry: Rc<RefCell<HitRegistry>>,
    pub visible_byte: usize,
    pub suppress_preview_sync: u8,
    pub suppress_edit_sync: u8,
    pub parse_gen: u64,
    pub _parse_task: Option<Task<()>>,
    pub search_query: String,
    pub search_regex: Option<Regex>,
    pub search_matches: Vec<usize>,
    pub search_index: usize,
    pub mermaid_show_source: HashSet<u64>,
    _editor_sub: Subscription,
}

impl TabState {
    pub fn is_blank_reusable(&self) -> bool {
        !self.document.is_open() && self.document.text.is_empty() && !self.document.dirty()
    }

    pub fn tab_title(&self) -> String {
        if self.document.is_open() {
            self.document.name()
        } else {
            "未命名.md".to_owned()
        }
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
}

fn canonical_path(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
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
            view.read(cx).tab().editor.read(cx).focus_handle.clone()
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
    pub tabs: Vec<TabState>,
    pub active_tab: usize,
    next_tab_id: u64,
    pub outline_open: bool,
    pub outline_width: f32,
    pub resizing_outline: bool,
    pub resizing_split: bool,
    pub resizing_width: Option<f32>,
    pub reader_scrollbar_drag: ScrollbarDrag,
    pub resize_start_x: Pixels,
    pub resize_start_width: f32,
    pub resize_start_ratio: f32,
    pub find_input: Entity<FindInput>,
    pub font_search_input: Entity<FindInput>,
    pub installed_fonts: Option<Arc<Vec<String>>>,
    pub open_font_picker: Option<FontSlot>,
    pub font_picker_query: String,
    pub font_picker_list: ListState,
    pub theme_preview_tab: ThemePreviewTab,
    pub math: Rc<RefCell<MathCache>>,
    pub mermaid: Rc<RefCell<MermaidCache>>,
    pub viewer: Option<ImageViewer>,
    pub settings: Settings,
    pub recent: RecentFiles,
    pub theme: ResolvedTheme,
    pub zoom: f32,
    pub file_menu_open: bool,
    pub recent_submenu_open: bool,
    pub width_menu_open: bool,
    pub mode_menu_open: bool,
    pub theme_modal_open: bool,
    pub find_open: bool,
    pub pending_unsaved: Option<PendingAction>,
    pub context_menu: Option<ContextMenuState>,
    pub status: Option<StatusBanner>,
    _status_task: Option<Task<()>>,
    last_reader_column_width: f32,
    last_viewport_width: f32,
}

impl Focusable for MarkItApp {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl MarkItApp {
    pub fn tab(&self) -> &TabState {
        &self.tabs[self.active_tab.min(self.tabs.len() - 1)]
    }

    pub fn tab_mut(&mut self) -> &mut TabState {
        let ix = self.active_tab.min(self.tabs.len() - 1);
        &mut self.tabs[ix]
    }

    fn tab_index_by_id(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    fn build_tab(&mut self, initial_mode: ViewMode, cx: &mut Context<Self>) -> TabState {
        let id = self.next_tab_id;
        self.next_tab_id += 1;

        let reader_list = ListState::new(0, ListAlignment::Top, px(300.0));
        let outline_list = ListState::new(0, ListAlignment::Top, px(120.0));
        let theme = self.theme.clone();
        let zoom = self.zoom;
        let editor = cx.new(|cx| SourceEditor::new(theme, zoom, cx));
        let weak_self = cx.weak_entity();

        let sub_editor = cx.subscribe(&editor, move |this, _, ev: &EditorEvent, cx| match ev {
            EditorEvent::Changed => this.on_editor_changed(id, cx),
            EditorEvent::ContextMenu(pos) => {
                this.context_menu = Some(ContextMenuState {
                    position: *pos,
                    kind: ContextMenuKind::Editor,
                });
                cx.notify();
            }
        });

        let weak_reader = weak_self.clone();
        reader_list.set_scroll_handler(move |ev: &ListScrollEvent, window, cx| {
            let visible = ev.visible_range.clone();
            let count = ev.count;
            let weak = weak_reader.clone();
            window.defer(cx, move |_, cx| {
                if let Some(view) = weak.upgrade() {
                    view.update(cx, |this, cx| {
                        this.on_reader_scrolled(id, visible.start, visible.end >= count, cx);
                    });
                }
            });
        });

        let weak_ed_scroll = weak_self;
        editor
            .read(cx)
            .set_scroll_handler(move |ev: &ListScrollEvent, window, cx| {
                let visible = ev.visible_range.clone();
                let count = ev.count;
                let weak = weak_ed_scroll.clone();
                window.defer(cx, move |_, cx| {
                    if let Some(view) = weak.upgrade() {
                        view.update(cx, |this, cx| {
                            this.on_editor_scrolled(id, visible.start, visible.end >= count, cx);
                        });
                    }
                });
            });

        TabState {
            id,
            document: Document::empty(),
            sections: Arc::new(Vec::new()),
            outline: Vec::new(),
            mode: initial_mode,
            split_return: if matches!(initial_mode, ViewMode::Edit) {
                ViewMode::Edit
            } else {
                ViewMode::Read
            },
            reader_list,
            outline_list,
            editor,
            selection: DocSelection::default(),
            hit_registry: Rc::new(RefCell::new(HitRegistry::default())),
            visible_byte: 0,
            suppress_preview_sync: 0,
            suppress_edit_sync: 0,
            parse_gen: 0,
            _parse_task: None,
            search_query: String::new(),
            search_regex: None,
            search_matches: Vec::new(),
            search_index: 0,
            mermaid_show_source: HashSet::new(),
            _editor_sub: sub_editor,
        }
    }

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
        let find_input = cx.new(FindInput::new);
        let font_search_input = cx.new(|cx| FindInput::new_with("font-search", "搜索字体…", true, cx));
        let font_picker_list = ListState::new(0, ListAlignment::Top, px(28.0));
        let weak_self = cx.weak_entity();

        let weak_font_change = weak_self.clone();
        let weak_font_esc = weak_self.clone();
        font_search_input.update(cx, |input, _| {
            input.set_callbacks(
                move |query, _w, cx| {
                    if let Some(view) = weak_font_change.upgrade() {
                        view.update(cx, |this, cx| this.update_font_picker_query(query, cx));
                    }
                },
                |_w, _cx| {},
                move |_w, cx| {
                    if let Some(view) = weak_font_esc.upgrade() {
                        view.update(cx, |this, cx| this.close_font_picker(cx));
                    }
                },
            );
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

        let weak_close = weak_self;
        window.on_window_should_close(cx, move |_window, cx| {
            if let Some(view) = weak_close.upgrade() {
                view.update(cx, |this, cx| {
                    if let Some(dirty_ix) = this.tabs.iter().position(|t| t.document.dirty()) {
                        this.active_tab = dirty_ix;
                        this.pending_unsaved = Some(PendingAction::CloseWindow);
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
            tabs: Vec::new(),
            active_tab: 0,
            next_tab_id: 1,
            outline_open: true,
            outline_width: 220.0,
            resizing_outline: false,
            resizing_split: false,
            resizing_width: None,
            reader_scrollbar_drag: ScrollbarDrag::default(),
            resize_start_x: px(0.0),
            resize_start_width: settings.content_width,
            resize_start_ratio: settings.split_ratio,
            find_input,
            font_search_input,
            installed_fonts: None,
            open_font_picker: None,
            font_picker_query: String::new(),
            font_picker_list,
            theme_preview_tab: ThemePreviewTab::Read,
            math: Rc::new(RefCell::new(MathCache::default())),
            mermaid: Rc::new(RefCell::new(MermaidCache::default())),
            viewer: None,
            settings,
            recent,
            theme,
            zoom,
            file_menu_open: false,
            recent_submenu_open: false,
            width_menu_open: false,
            mode_menu_open: false,
            theme_modal_open: false,
            find_open: false,
            pending_unsaved: None,
            context_menu: None,
            status: None,
            _status_task: None,
            last_reader_column_width: DEFAULT_CONTENT_WIDTH,
            last_viewport_width: f32::from(window.viewport_size().width),
        };

        let initial_tab = app.build_tab(initial_mode, cx);
        app.tabs.push(initial_tab);
        if let Some(path) = initial_path {
            app.load_file_into_tab(0, path, Some(window), cx);
        } else if matches!(initial_mode, ViewMode::Edit) {
            window.set_window_title("未命名.md — Markit");
        }
        app
    }

    fn sync_window_title(&self, window: &mut Window) {
        let tab = self.tab();
        let title = if tab.document.is_open() {
            format!("{} — Markit", tab.document.name())
        } else if matches!(tab.mode, ViewMode::Edit | ViewMode::Split) || tab.document.dirty() {
            "未命名.md — Markit".to_owned()
        } else {
            "Markit".to_owned()
        };
        window.set_window_title(&title);
    }

    fn close_menus(&mut self) {
        self.file_menu_open = false;
        self.recent_submenu_open = false;
        self.width_menu_open = false;
        self.mode_menu_open = false;
    }

    fn remeasure_all_tabs(&mut self, cx: &mut Context<Self>) {
        let editors: Vec<_> = self
            .tabs
            .iter()
            .map(|t| {
                t.reader_list.remeasure();
                t.outline_list.remeasure();
                t.editor.clone()
            })
            .collect();
        for ed in editors {
            ed.update(cx, |ed, cx| ed.remeasure(cx));
        }
    }

    pub fn start_blank_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = {
            let tab = self.tab_mut();
            tab.mode = ViewMode::Edit;
            tab.split_return = ViewMode::Edit;
            tab.editor.read(cx).focus_handle.clone()
        };
        self.sync_window_title(window);
        window.focus(&focus, cx);
        cx.notify();
    }

    pub fn new_tab_in_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_menus();
        self.viewer = None;
        let new_tab = self.build_tab(ViewMode::Edit, cx);
        let focus = new_tab.editor.read(cx).focus_handle.clone();
        self.tabs.push(new_tab);
        self.active_tab = self.tabs.len() - 1;
        self.sync_find_input_to_active_tab(cx);
        self.sync_window_title(window);
        window.focus(&focus, cx);
        cx.notify();
    }

    pub fn activate_tab(
        &mut self,
        index: usize,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        if self.tabs.is_empty() {
            return;
        }
        let target = index.min(self.tabs.len() - 1);
        self.close_menus();
        self.context_menu = None;
        self.viewer = None;
        self.active_tab = target;
        self.reader_scrollbar_drag.active = false;
        self.tab().reader_list.remeasure();
        self.tab().outline_list.remeasure();
        let ed = self.tab().editor.clone();
        let mode = self.tab().mode;
        ed.update(cx, |ed, cx| ed.remeasure(cx));
        self.sync_find_input_to_active_tab(cx);
        if let Some(w) = window {
            self.sync_window_title(w);
            if matches!(mode, ViewMode::Edit | ViewMode::Split) {
                let focus = ed.read(cx).focus_handle.clone();
                w.focus(&focus, cx);
            } else {
                w.focus(&self.focus_handle, cx);
            }
        }
        cx.notify();
    }

    pub fn step_tab(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.len() < 2 {
            return;
        }
        let len = self.tabs.len() as isize;
        let next = (self.active_tab as isize + delta).rem_euclid(len) as usize;
        self.activate_tab(next, Some(window), cx);
    }

    fn sync_find_input_to_active_tab(&self, cx: &mut Context<Self>) {
        if !self.find_open {
            return;
        }
        let q = self.tab().search_query.clone();
        self.find_input.update(cx, |input, cx| {
            input.text = q;
            input.selected_range = input.text.len()..input.text.len();
            cx.notify();
        });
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

    fn load_file_into_tab(
        &mut self,
        tab_ix: usize,
        path: &Path,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) -> bool {
        match Document::open(path) {
            Ok(doc) => {
                let text = doc.text.clone();
                let doc_name = doc.name();
                let doc_path = doc.path.clone();
                let sections = Arc::new(document::parse(&text));
                let outline = document::outline(&sections);
                let ed = {
                    let tab = &mut self.tabs[tab_ix];
                    tab.document = doc;
                    tab.sections = sections;
                    tab.outline = outline;
                    tab.selection.clear();
                    tab.hit_registry.borrow_mut().clear_all();
                    tab.visible_byte = 0;
                    tab.mode = ViewMode::Read;
                    tab.split_return = ViewMode::Read;
                    tab.mermaid_show_source.clear();
                    tab.reader_list.reset(tab.sections.len());
                    tab.outline_list.reset(tab.outline.len());
                    tab.recompute_search();
                    tab.editor.clone()
                };
                ed.update(cx, |ed, cx| ed.set_document(text, cx));
                self.active_tab = tab_ix;
                self.viewer = None;
                if self.settings.recent_enabled {
                    let _ = self.recent.record(&doc_path);
                }
                if let Some(w) = window {
                    self.sync_window_title(w);
                    w.focus(&self.focus_handle, cx);
                }
                self.set_status(format!("已打开 {doc_name}"), false, cx);
                cx.notify();
                true
            }
            Err(error) => {
                self.set_status(format!("无法打开文件：{error}"), true, cx);
                false
            }
        }
    }

    fn on_editor_changed(&mut self, tab_id: u64, cx: &mut Context<Self>) {
        let Some(ix) = self.tab_index_by_id(tab_id) else {
            return;
        };
        let text = self.tabs[ix].editor.read(cx).text().to_owned();
        if text == self.tabs[ix].document.text {
            return;
        }
        let generation = {
            let tab = &mut self.tabs[ix];
            tab.document.text = text.clone();
            tab.parse_gen += 1;
            tab.parse_gen
        };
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
                let Some(ix) = app.tab_index_by_id(tab_id) else {
                    return;
                };
                let tab = &mut app.tabs[ix];
                if tab.parse_gen != generation {
                    return;
                }
                let anchor = tab.reader_list.logical_scroll_top();
                tab.sections = Arc::new(parsed.0);
                tab.outline = parsed.1;
                tab.reader_list.reset(tab.sections.len());
                tab.reader_list.scroll_to(anchor);
                tab.outline_list.reset(tab.outline.len());
                tab.recompute_search();
                cx.notify();
            });
        });
        self.tabs[ix]._parse_task = Some(task);
        cx.notify();
    }

    fn on_reader_scrolled(
        &mut self,
        tab_id: u64,
        start_ix: usize,
        at_end: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.tab_index_by_id(tab_id) else {
            return;
        };
        let (byte, split_editor) = {
            let tab = &mut self.tabs[ix];
            if tab.suppress_preview_sync > 0 {
                tab.suppress_preview_sync -= 1;
                return;
            }
            if tab.sections.is_empty() {
                return;
            }
            let byte = if start_ix == 0 {
                0
            } else if at_end {
                tab.document.text.len()
            } else {
                tab.sections
                    .get(start_ix)
                    .map(|s| s.source.start)
                    .unwrap_or(tab.document.text.len())
            };
            tab.visible_byte = byte;
            if matches!(tab.mode, ViewMode::Split) {
                tab.suppress_edit_sync = 2;
                (byte, Some(tab.editor.clone()))
            } else {
                (byte, None)
            }
        };
        if let Some(ed) = split_editor {
            ed.update(cx, |ed, cx| ed.scroll_to_byte(byte, false, cx));
        }
    }

    fn on_editor_scrolled(
        &mut self,
        tab_id: u64,
        start_line: usize,
        at_end: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.tab_index_by_id(tab_id) else {
            return;
        };
        if self.tabs[ix].suppress_edit_sync > 0 {
            self.tabs[ix].suppress_edit_sync -= 1;
            return;
        }
        let byte = if start_line == 0 {
            0
        } else if at_end {
            self.tabs[ix].document.text.len()
        } else {
            self.tabs[ix].editor.read(cx).top_visible_byte()
        };
        let tab = &mut self.tabs[ix];
        tab.visible_byte = byte;
        if matches!(tab.mode, ViewMode::Split) && !tab.sections.is_empty() {
            let sec_ix = document::section_for_byte(&tab.sections, byte);
            tab.suppress_preview_sync = 2;
            tab.reader_list.scroll_to(ListOffset {
                item_ix: sec_ix,
                offset_in_item: px(0.0),
            });
            cx.notify();
        }
    }

    pub fn set_view_mode(&mut self, target: ViewMode, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.tab().mode;
        if current == target {
            return;
        }
        let current_byte = if matches!(current, ViewMode::Edit | ViewMode::Split) {
            self.tab().editor.read(cx).top_visible_byte()
        } else {
            self.tab().visible_byte
        };
        self.tab_mut().visible_byte = current_byte;
        match target {
            ViewMode::Read => {
                let tab = self.tab_mut();
                tab.mode = ViewMode::Read;
                tab.split_return = ViewMode::Read;
                let sec_ix = document::section_for_byte(&tab.sections, current_byte);
                tab.suppress_preview_sync = 2;
                tab.reader_list.reset(tab.sections.len());
                tab.reader_list.scroll_to(ListOffset {
                    item_ix: sec_ix,
                    offset_in_item: px(0.0),
                });
                window.focus(&self.focus_handle, cx);
            }
            ViewMode::Edit => {
                let ed = {
                    let tab = self.tab_mut();
                    tab.mode = ViewMode::Edit;
                    tab.split_return = ViewMode::Edit;
                    tab.suppress_edit_sync = 2;
                    tab.editor.clone()
                };
                ed.update(cx, |ed, cx| {
                    ed.scroll_to_byte(current_byte, true, cx);
                    ed.remeasure(cx);
                    window.focus(&ed.focus_handle, cx);
                });
            }
            ViewMode::Split => {
                let ed = {
                    let tab = self.tab_mut();
                    if !matches!(current, ViewMode::Split) {
                        tab.split_return = current;
                    }
                    tab.mode = ViewMode::Split;
                    let sec_ix = document::section_for_byte(&tab.sections, current_byte);
                    tab.suppress_edit_sync = 2;
                    tab.suppress_preview_sync = 2;
                    tab.reader_list.remeasure();
                    tab.reader_list.scroll_to(ListOffset {
                        item_ix: sec_ix,
                        offset_in_item: px(0.0),
                    });
                    tab.editor.clone()
                };
                ed.update(cx, |ed, cx| {
                    ed.scroll_to_byte(current_byte, false, cx);
                    ed.remeasure(cx);
                    window.focus(&ed.focus_handle, cx);
                });
            }
        }
        self.sync_window_title(window);
        cx.notify();
    }

    pub fn toggle_edit_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = match self.tab().mode {
            ViewMode::Read => ViewMode::Edit,
            ViewMode::Edit | ViewMode::Split => ViewMode::Read,
        };
        self.set_view_mode(target, window, cx);
    }

    pub fn toggle_split_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = if matches!(self.tab().mode, ViewMode::Split) {
            self.tab().split_return
        } else {
            ViewMode::Split
        };
        self.set_view_mode(target, window, cx);
    }

    pub fn toggle_split_swap(&mut self, cx: &mut Context<Self>) {
        self.settings.split_editor_left = !self.settings.split_editor_left;
        self.settings.split_ratio =
            (1.0 - self.settings.split_ratio).clamp(MIN_SPLIT_RATIO, MAX_SPLIT_RATIO);
        let _ = self.settings.save();
        self.remeasure_all_tabs(cx);
        let msg = if self.settings.split_editor_left {
            "已切换为左源码 / 右预览"
        } else {
            "已切换为左预览 / 右源码"
        };
        self.set_status(msg, false, cx);
    }

    pub fn toggle_outline(&mut self, cx: &mut Context<Self>) {
        self.outline_open = !self.outline_open;
        self.remeasure_all_tabs(cx);
        cx.notify();
    }

    pub fn toggle_file_menu(&mut self, cx: &mut Context<Self>) {
        let next = !self.file_menu_open;
        self.close_menus();
        self.file_menu_open = next;
        cx.notify();
    }

    pub fn toggle_width_menu(&mut self, cx: &mut Context<Self>) {
        let next = !self.width_menu_open;
        self.close_menus();
        self.width_menu_open = next;
        cx.notify();
    }

    pub fn toggle_mode_menu(&mut self, cx: &mut Context<Self>) {
        let next = !self.mode_menu_open;
        self.close_menus();
        self.mode_menu_open = next;
        cx.notify();
    }

    pub fn toggle_theme_modal(&mut self, cx: &mut Context<Self>) {
        self.close_menus();
        self.theme_modal_open = !self.theme_modal_open;
        if !self.theme_modal_open {
            self.open_font_picker = None;
            self.font_picker_query.clear();
        }
        cx.notify();
    }

    pub fn ensure_installed_fonts(&mut self, window: &Window) {
        if self.installed_fonts.is_none() {
            let mut names = window.text_system().all_font_names();
            names.retain(|name| !name.starts_with('.'));
            self.installed_fonts = Some(Arc::new(names));
        }
    }

    pub fn open_font_picker_for(
        &mut self,
        slot: FontSlot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.open_font_picker == Some(slot) {
            self.close_font_picker(cx);
            return;
        }
        self.ensure_installed_fonts(window);
        self.open_font_picker = Some(slot);
        self.font_picker_query.clear();
        let installed = self.installed_fonts.as_deref().map(Vec::as_slice).unwrap_or(&[]);
        let row_count = modals::build_font_picker_rows(slot, installed, "").len();
        self.font_picker_list.reset(row_count);
        self.font_search_input.update(cx, |input, cx| {
            input.text.clear();
            input.selected_range = 0..0;
            window.focus(&input.focus_handle, cx);
            cx.notify();
        });
        cx.notify();
    }

    pub fn close_font_picker(&mut self, cx: &mut Context<Self>) {
        self.open_font_picker = None;
        self.font_picker_query.clear();
        cx.notify();
    }

    pub fn update_font_picker_query(&mut self, query: String, cx: &mut Context<Self>) {
        self.font_picker_query = query;
        if let Some(slot) = self.open_font_picker {
            let installed = self.installed_fonts.as_deref().map(Vec::as_slice).unwrap_or(&[]);
            let row_count =
                modals::build_font_picker_rows(slot, installed, &self.font_picker_query).len();
            self.font_picker_list.reset(row_count);
        }
        cx.notify();
    }

    pub fn select_font_for_slot(
        &mut self,
        slot: FontSlot,
        family: String,
        cx: &mut Context<Self>,
    ) {
        match slot {
            FontSlot::Cjk => {
                self.settings.theme.cjk_font = family;
                self.settings.theme.body_font.clear();
            }
            FontSlot::Latin => {
                self.settings.theme.latin_font = family;
                self.settings.theme.body_font.clear();
            }
            FontSlot::Mono => {
                self.settings.theme.mono_font = family;
            }
        }
        self.open_font_picker = None;
        self.font_picker_query.clear();
        self.apply_settings_change(cx);
    }

    pub fn reset_theme_defaults(&mut self, cx: &mut Context<Self>) {
        self.settings.theme = ThemeConfig::default();
        self.open_font_picker = None;
        self.font_picker_query.clear();
        self.apply_settings_change(cx);
        self.set_status("已恢复默认外观设置", false, cx);
    }

    pub fn clear_recent_files(&mut self, cx: &mut Context<Self>) {
        match self.recent.clear() {
            Ok(()) => self.set_status("已清空最近打开记录", false, cx),
            Err(err) => self.set_status(format!("清空失败：{err}"), true, cx),
        }
    }

    pub fn toggle_recent_enabled(&mut self, cx: &mut Context<Self>) {
        self.settings.recent_enabled = !self.settings.recent_enabled;
        if !self.settings.recent_enabled {
            let _ = self.recent.clear();
        }
        let _ = self.settings.save();
        let msg = if self.settings.recent_enabled {
            "已启用最近打开记录"
        } else {
            "已禁用并清空最近打开记录"
        };
        self.set_status(msg, false, cx);
    }

    pub fn register_platform_associations(&mut self, cx: &mut Context<Self>) {
        let result = assoc::register_file_associations(cx);
        self.set_status(result.message, result.is_error, cx);
    }

    pub fn copy_document_path(&mut self, cx: &mut Context<Self>) {
        if self.tab().document.is_open() {
            let full = self.tab().document.path.display().to_string();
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
        for tab in &self.tabs {
            tab.reader_list.remeasure();
        }
        cx.notify();
    }

    pub fn apply_settings_change(&mut self, cx: &mut Context<Self>) {
        self.settings.clamp();
        self.theme = self.settings.theme.resolve();
        let _ = self.settings.save();
        let theme = self.theme.clone();
        let zoom = self.zoom;
        let editors: Vec<_> = self
            .tabs
            .iter()
            .map(|t| {
                t.reader_list.remeasure();
                t.outline_list.remeasure();
                t.editor.clone()
            })
            .collect();
        for ed in editors {
            ed.update(cx, |ed, cx| ed.apply_theme_and_zoom(theme.clone(), zoom, cx));
        }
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
        let editors: Vec<_> = self
            .tabs
            .iter()
            .map(|t| {
                t.reader_list.remeasure();
                t.outline_list.remeasure();
                t.editor.clone()
            })
            .collect();
        for ed in editors {
            ed.update(cx, |ed, cx| ed.apply_theme_and_zoom(theme.clone(), zoom, cx));
        }
        cx.notify();
    }

    pub fn reset_zoom(&mut self, cx: &mut Context<Self>) {
        self.zoom = 1.0;
        let theme = self.theme.clone();
        let editors: Vec<_> = self
            .tabs
            .iter()
            .map(|t| {
                t.reader_list.remeasure();
                t.outline_list.remeasure();
                t.editor.clone()
            })
            .collect();
        for ed in editors {
            ed.update(cx, |ed, cx| ed.apply_theme_and_zoom(theme.clone(), 1.0, cx));
        }
        cx.notify();
    }

    pub fn jump_to_heading(
        &mut self,
        section_ix: usize,
        byte: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mode_ed = {
            let tab = self.tab_mut();
            tab.visible_byte = byte;
            tab.suppress_preview_sync = 2;
            tab.suppress_edit_sync = 2;
            tab.reader_list.scroll_to(ListOffset {
                item_ix: section_ix,
                offset_in_item: px(0.0),
            });
            matches!(tab.mode, ViewMode::Edit | ViewMode::Split)
                .then_some((tab.mode, tab.editor.clone()))
        };
        if let Some((mode, ed)) = mode_ed {
            ed.update(cx, |ed, cx| {
                ed.scroll_to_byte(byte, true, cx);
                if matches!(mode, ViewMode::Edit) {
                    window.focus(&ed.focus_handle, cx);
                }
            });
        }
        cx.notify();
    }

    pub fn save_document(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.tab().document.is_open() {
            return false;
        }
        let result = self.tab_mut().document.save();
        match result {
            Ok(()) => {
                let name = self.tab().document.name();
                self.set_status(format!("已保存 {name}"), false, cx);
                true
            }
            Err(err) => {
                self.set_status(format!("保存失败：{err}"), true, cx);
                false
            }
        }
    }

    pub fn save_or_save_as(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tab().document.is_open() {
            self.save_document(cx);
        } else {
            self.request_save_as_dialog(window, cx, None);
        }
    }

    pub fn request_new_document(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        open_markit_window(None, ViewMode::Edit, cx);
    }

    pub fn request_open_path(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let target = canonical_path(&path);
        if let Some(existing_ix) = self
            .tabs
            .iter()
            .position(|t| t.document.is_open() && canonical_path(&t.document.path) == target)
        {
            self.activate_tab(existing_ix, Some(window), cx);
            self.set_status("已切换到已打开的标签页", false, cx);
            return;
        }

        if self.tab().is_blank_reusable() {
            self.load_file_into_tab(self.active_tab, &path, Some(window), cx);
            return;
        }

        let prev_active = self.active_tab;
        let new_tab = self.build_tab(ViewMode::Read, cx);
        let new_ix = self.tabs.len();
        self.tabs.push(new_tab);
        if !self.load_file_into_tab(new_ix, &path, Some(window), cx) {
            self.tabs.pop();
            self.active_tab = prev_active.min(self.tabs.len() - 1);
            cx.notify();
        }
    }

    pub fn request_open_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let win_handle = window.window_handle();
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("打开 Markdown 文档".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                let _ = win_handle.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |app, cx| {
                        for p in paths {
                            app.request_open_path(p, window, cx);
                        }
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
        let tab_id = self.tab().id;
        let dir = self
            .tab()
            .document
            .path
            .parent()
            .filter(|p| p.is_dir())
            .map(Path::to_path_buf)
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."));
        let suggested = if self.tab().document.is_open() {
            self.tab().document.name()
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
                    .update(cx, |app, cx| {
                        let Some(ix) = app.tab_index_by_id(tab_id) else {
                            return false;
                        };
                        match app.tabs[ix].document.save_as(&dest) {
                            Ok(()) => {
                                let path = app.tabs[ix].document.path.clone();
                                let name = app.tabs[ix].document.name();
                                if app.settings.recent_enabled {
                                    let _ = app.recent.record(&path);
                                }
                                app.set_status(format!("已保存 {name}"), false, cx);
                                true
                            }
                            Err(err) => {
                                app.set_status(format!("保存失败：{err}"), true, cx);
                                false
                            }
                        }
                    })
                    .unwrap_or(false);
                if saved_ok {
                    let _ = win_handle.update(cx, |_, window, cx| {
                        let _ = this.update(cx, |app, cx| {
                            app.sync_window_title(window);
                            if let Some(pending) = after {
                                app.complete_pending_action(pending, true, window, cx);
                            }
                        });
                    });
                }
            }
        })
        .detach();
    }

    pub fn request_export_pdf_dialog(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.tab().document.is_open() && self.tab().document.text.trim().is_empty() {
            self.set_status("没有可导出的内容。", true, cx);
            return;
        }
        let dir = self
            .tab()
            .document
            .path
            .parent()
            .filter(|p| p.is_dir())
            .map(Path::to_path_buf)
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."));
        let stem = self
            .tab()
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
                    let tab = app.tab();
                    let doc_path = tab.document.path.clone();
                    let title = if tab.document.is_open() {
                        tab.document.name()
                    } else {
                        "Markit".to_owned()
                    };
                    let text = tab.document.text.clone();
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

    pub fn open_mermaid_lightbox(
        &mut self,
        image: Arc<Image>,
        svg_bytes: Arc<[u8]>,
        source: String,
        natural_size: (f32, f32),
        cx: &mut Context<Self>,
    ) {
        self.viewer = Some(ImageViewer::new_svg(
            image,
            svg_bytes,
            source,
            "Mermaid 图表".to_owned(),
            natural_size,
        ));
        cx.notify();
    }

    pub fn close_lightbox(&mut self, cx: &mut Context<Self>) {
        self.viewer = None;
        cx.notify();
    }

    fn remove_tab_at(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.len() <= 1 {
            window.remove_window();
            return;
        }
        self.tabs.remove(ix);
        if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        } else if ix < self.active_tab {
            self.active_tab -= 1;
        }
        let target = self.active_tab;
        self.activate_tab(target, Some(window), cx);
    }

    pub fn request_close_tab_by_id(
        &mut self,
        tab_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.tab_index_by_id(tab_id) else {
            return;
        };
        if self.tabs[ix].document.dirty() {
            self.activate_tab(ix, Some(window), cx);
            self.pending_unsaved = Some(PendingAction::CloseTab(tab_id));
            cx.notify();
        } else {
            self.remove_tab_at(ix, window, cx);
        }
    }

    pub fn request_close_active_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.tab().id;
        self.request_close_tab_by_id(id, window, cx);
    }

    pub fn request_close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(dirty_ix) = self.tabs.iter().position(|t| t.document.dirty()) {
            self.activate_tab(dirty_ix, Some(window), cx);
            self.pending_unsaved = Some(PendingAction::CloseWindow);
            cx.notify();
        } else {
            window.remove_window();
        }
    }

    pub fn complete_pending_action(
        &mut self,
        pending: PendingAction,
        saved: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match pending {
            PendingAction::CloseTab(tab_id) => {
                if let Some(ix) = self.tab_index_by_id(tab_id) {
                    self.remove_tab_at(ix, window, cx);
                }
            }
            PendingAction::CloseWindow => {
                if !saved {
                    if self.tabs.len() > 1 {
                        let ix = self.active_tab;
                        self.tabs.remove(ix);
                        if self.active_tab >= self.tabs.len() {
                            self.active_tab = self.tabs.len() - 1;
                        }
                    } else {
                        window.remove_window();
                        return;
                    }
                }
                if let Some(next_dirty) = self.tabs.iter().position(|t| t.document.dirty()) {
                    self.activate_tab(next_dirty, Some(window), cx);
                    self.pending_unsaved = Some(PendingAction::CloseWindow);
                    cx.notify();
                } else {
                    window.remove_window();
                }
            }
        }
    }

    pub fn copy_reader_selection(&mut self, cx: &mut Context<Self>) {
        let copied = self.tab().selection.extract_text(&self.tab().sections);
        if !copied.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(copied));
            self.set_status("已复制到剪贴板", false, cx);
        }
    }

    pub fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find_open = true;
        let q = self.tab().search_query.clone();
        self.find_input.update(cx, |input, cx| {
            input.text = q;
            window.focus(&input.focus_handle, cx);
            input.selected_range = 0..input.text.len();
            cx.notify();
        });
        cx.notify();
    }

    pub fn close_find(&mut self, cx: &mut Context<Self>) {
        self.find_open = false;
        let tab = self.tab_mut();
        tab.search_regex = None;
        tab.search_matches.clear();
        cx.notify();
    }

    pub fn update_search(&mut self, query: String, cx: &mut Context<Self>) {
        let tab = self.tab_mut();
        tab.search_query = query;
        tab.recompute_search();
        if let Some(&sec_ix) = tab.search_matches.first() {
            tab.reader_list.scroll_to_reveal_item(sec_ix);
        }
        cx.notify();
    }

    pub fn step_search(&mut self, delta: isize, cx: &mut Context<Self>) {
        let tab = self.tab_mut();
        if tab.search_matches.is_empty() {
            return;
        }
        let len = tab.search_matches.len() as isize;
        tab.search_index = (tab.search_index as isize + delta).rem_euclid(len) as usize;
        let sec_ix = tab.search_matches[tab.search_index];
        tab.reader_list.scroll_to_reveal_item(sec_ix);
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
            ReaderEvent::ToggleMermaidSource(hash) => {
                let tab = self.tab_mut();
                if !tab.mermaid_show_source.remove(&hash) {
                    tab.mermaid_show_source.insert(hash);
                }
                tab.reader_list.remeasure();
                cx.notify();
            }
            ReaderEvent::PreviewMermaid {
                image,
                svg_bytes,
                source,
                natural_size,
            } => self.open_mermaid_lightbox(image, svg_bytes, source, natural_size, cx),
            ReaderEvent::MermaidContextMenu {
                image,
                svg_bytes,
                source,
                natural_size,
                position,
            } => {
                self.context_menu = Some(ContextMenuState {
                    position,
                    kind: ContextMenuKind::Mermaid {
                        image,
                        svg_bytes,
                        source,
                        natural_size,
                        allow_preview: true,
                    },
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
        let preview_fraction = if self.settings.split_editor_left {
            1.0 - self.settings.split_ratio
        } else {
            self.settings.split_ratio
        };
        let tab_mode = self.tab().mode;
        let avail_w = match tab_mode {
            ViewMode::Split => {
                ((f32::from(vp.width) - outline_w) * preview_fraction - 44.0).max(200.0)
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

        let is_empty = !self.tab().document.is_open() && self.tab().document.text.trim().is_empty();
        let tab_id = self.tab().id;
        let reader_list = self.tab().reader_list.clone();
        let hit_registry = self.tab().hit_registry.clone();
        let scrollbar = if is_empty {
            None
        } else {
            render_vertical_scrollbar(
                "reader-scrollbar",
                &reader_list,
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
                this.close_menus();
                this.context_menu = None;
                window.focus(&this.focus_handle, cx);
                let hit = this.tab().hit_registry.borrow().hit_test(ev.position);
                let sel = &mut this.tab_mut().selection;
                if let Some(pt) = hit {
                    sel.anchor = Some(pt);
                    sel.focus = Some(pt);
                    sel.dragging = true;
                } else {
                    sel.clear();
                }
                cx.notify();
            }))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if this.tab().selection.dragging {
                    if ev.pressed_button != Some(MouseButton::Left) {
                        this.tab_mut().selection.dragging = false;
                        return;
                    }
                    let hit = this.tab().hit_registry.borrow().hit_test(ev.position);
                    if let Some(pt) = hit
                        && this.tab().selection.focus != Some(pt)
                    {
                        this.tab_mut().selection.focus = Some(pt);
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, _| {
                this.tab_mut().selection.dragging = false;
            }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, _| {
                this.tab_mut().selection.dragging = false;
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                if !this.tab().selection.is_empty() {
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
                                .child("拖拽 .md 文件到窗口，或点击左上角文件图标开始阅读"),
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
                            .id(gpui::ElementId::Name(SharedString::from(format!(
                                "reader-tab-{tab_id}"
                            ))))
                            .w(px(col_w))
                            .flex_shrink_0()
                            .h_full()
                            .pt(px(20.0))
                            .pr(px(8.0))
                            .child(reader::HitRegistryReset {
                                registry: hit_registry,
                                child: list(reader_list, move |ix, _window, cx| {
                                    let on_ev = on_event.clone();
                                    view.update(cx, |this, _| {
                                        let tab = this.tab();
                                        let Some(section) = tab.sections.get(ix) else {
                                            return div().into_any_element();
                                        };
                                        let is_last = ix + 1 == tab.sections.len();
                                        let mut math = this.math.borrow_mut();
                                        let mut mermaid = this.mermaid.borrow_mut();
                                        reader::render_section(
                                            section,
                                            ix,
                                            is_last,
                                            &tab.document.path,
                                            &this.theme,
                                            this.zoom,
                                            (col_w - 8.0).max(80.0),
                                            &mut math,
                                            &mut mermaid,
                                            &tab.mermaid_show_source,
                                            tab.search_regex.as_ref(),
                                            &tab.selection,
                                            &tab.hit_registry,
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
            let list = self.tab().reader_list.clone();
            if self.reader_scrollbar_drag.update_drag(&list, ev.position.y) {
                cx.notify();
            }
            return;
        }
        if self.resizing_outline {
            let dx = f32::from(ev.position.x - self.resize_start_x);
            self.outline_width = (self.resize_start_width + dx).clamp(140.0, 420.0);
            self.remeasure_all_tabs(cx);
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
            self.remeasure_all_tabs(cx);
            cx.notify();
            return;
        }
        if let Some(sign) = self.resizing_width {
            let dx = f32::from(ev.position.x - self.resize_start_x);
            let new_w = (self.resize_start_width + sign * 2.0 * dx)
                .clamp(MIN_CONTENT_WIDTH, MAX_CONTENT_WIDTH);
            self.settings.content_width = new_w;
            self.settings.full_width = false;
            for tab in &self.tabs {
                tab.reader_list.remeasure();
            }
            cx.notify();
        }
    }

    fn on_root_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.reader_scrollbar_drag.active {
            self.reader_scrollbar_drag.active = false;
            self.tab().reader_list.scrollbar_drag_ended();
        }
        self.tab_mut().selection.dragging = false;
        if self.resizing_split || self.resizing_width.is_some() {
            let _ = self.settings.save();
            self.remeasure_all_tabs(cx);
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
            self.remeasure_all_tabs(cx);
        }
        let theme = self.theme.clone();
        let mode = self.tab().mode;
        let editor_entity = self.tab().editor.clone();

        let main_area = match mode {
            ViewMode::Read => self.render_reader_pane(window, cx).into_any_element(),
            ViewMode::Edit => div()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(editor_entity)
                .into_any_element(),
            ViewMode::Split => {
                let left_ratio = self.settings.split_ratio;
                let right_ratio = 1.0 - left_ratio;
                let divider = div()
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
                                this.remeasure_all_tabs(cx);
                                cx.notify();
                            } else {
                                this.resizing_split = true;
                                this.resize_start_x = ev.position.x;
                                this.resize_start_ratio = this.settings.split_ratio;
                            }
                        }),
                    );
                let preview_pane = div().flex_1().min_w_0().h_full().flex().child(
                    self.render_reader_pane(window, cx),
                );
                let editor_pane = div().flex_1().min_w_0().h_full().child(editor_entity);
                let (left_el, right_el) = if self.settings.split_editor_left {
                    (editor_pane.into_any_element(), preview_pane.into_any_element())
                } else {
                    (preview_pane.into_any_element(), editor_pane.into_any_element())
                };
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(
                        div()
                            .w(gpui::relative(left_ratio))
                            .min_w(px(180.0))
                            .h_full()
                            .flex()
                            .child(left_el),
                    )
                    .child(divider)
                    .child(
                        div()
                            .w(gpui::relative(right_ratio))
                            .min_w(px(180.0))
                            .h_full()
                            .flex()
                            .child(right_el),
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
            .font(theme.body_font_spec(FontWeight::NORMAL, FontStyle::Normal))
            .key_context("MarkIt")
            .track_focus(&self.focus_handle)
            .on_drop::<ExternalPaths>(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                for p in paths.paths() {
                    this.request_open_path(p.clone(), window, cx);
                }
            }))
            .on_scroll(cx.listener(Self::on_root_scroll))
            .on_mouse_move(cx.listener(Self::on_root_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_root_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_root_mouse_up))
            .on_action(cx.listener(|this, _: &AppNew, window, cx| this.request_new_document(window, cx)))
            .on_action(cx.listener(|this, _: &AppNewTab, window, cx| this.new_tab_in_window(window, cx)))
            .on_action(cx.listener(|this, _: &AppCloseTab, window, cx| this.request_close_active_tab(window, cx)))
            .on_action(cx.listener(|this, _: &AppNextTab, window, cx| this.step_tab(1, window, cx)))
            .on_action(cx.listener(|this, _: &AppPrevTab, window, cx| this.step_tab(-1, window, cx)))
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
                } else if this.open_font_picker.is_some() {
                    this.close_font_picker(cx);
                } else if this.file_menu_open
                    || this.recent_submenu_open
                    || this.width_menu_open
                    || this.mode_menu_open
                    || this.theme_modal_open
                {
                    this.close_menus();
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
            .child(titlebar::render_titlebar(self, window, cx));

        if let Some(tab_bar) = titlebar::render_tab_bar(self, cx) {
            root = root.child(tab_bar);
        }

        root = root.child(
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
        if self.mode_menu_open {
            root = root.child(modals::render_mode_menu(self, cx));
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
                        let kind = match &v.source {
                            LightboxSource::File(pic) => {
                                ContextMenuKind::Picture(pic.clone(), false)
                            }
                            LightboxSource::Svg {
                                image,
                                svg_bytes,
                                mermaid_source,
                                ..
                            } => ContextMenuKind::Mermaid {
                                image: image.clone(),
                                svg_bytes: svg_bytes.clone(),
                                source: mermaid_source.clone(),
                                natural_size: v.natural_size,
                                allow_preview: false,
                            },
                        };
                        this.context_menu = Some(ContextMenuState {
                            position: ev.position,
                            kind,
                        });
                        cx.notify();
                    }
                },
            );
            root = root.child(overlay);
        }
        if self.theme_modal_open {
            self.ensure_installed_fonts(window);
            root = root.child(modals::render_theme_modal(self, window, cx));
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
            assert_eq!(app.tab().mode, ViewMode::Read);
            assert!(app.outline_open);
            assert_eq!(app.tab().outline.len(), 2);

            app.copy_document_path(cx);

            app.set_view_mode(ViewMode::Edit, window, cx);
            assert_eq!(app.tab().mode, ViewMode::Edit);
            assert!(app.outline_open);

            app.toggle_split_mode(window, cx);
            assert_eq!(app.tab().mode, ViewMode::Split);
            assert!(!app.settings.split_editor_left);
            app.settings.split_ratio = 0.4;
            app.toggle_split_swap(cx);
            assert!(app.settings.split_editor_left);
            assert!((app.settings.split_ratio - 0.6).abs() < 0.001);

            app.toggle_split_mode(window, cx);
            assert_eq!(app.tab().mode, ViewMode::Edit);

            app.settings.theme.preset = ThemePreset::Dark;
            app.apply_settings_change(cx);
            assert!(app.theme.is_dark);

            let tab_id = app.tab().id;
            app.tab().editor.update(cx, |ed, cx| {
                ed.set_document("# 新标题\n\n## 新增子节\n\n### 第三级\n".to_owned(), cx);
                cx.emit(EditorEvent::Changed);
            });
            app.on_editor_changed(tab_id, cx);
        });

        let expected_path =
            view.read_with(cx, |app, _| app.tab().document.path.display().to_string());
        assert_eq!(
            cx.read_from_clipboard().and_then(|c| c.text()),
            Some(expected_path)
        );

        cx.executor().advance_clock(Duration::from_millis(120));
        cx.run_until_parked();

        view.read_with(cx, |app, _| {
            assert_eq!(app.tab().outline.len(), 3);
            assert_eq!(app.tab().outline[0].text, "新标题");
            assert_eq!(app.tab().outline[2].text, "第三级");
        });
    }

    #[gpui::test]
    fn multi_tab_open_dedup_new_tab_dirty_close_and_new_window(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file1 = dir.path().join("first.md");
        let file2 = dir.path().join("second.md");
        fs::write(&file1, "# First\n").unwrap();
        fs::write(&file2, "# Second\n").unwrap();

        let (view, cx) = cx.add_window_view(|window, cx| {
            MarkItApp::new_with_mode(None, ViewMode::Read, window, cx)
        });
        view.update_in(cx, |app, window, cx| {
            // Blank initial tab is reused when opening first file
            assert_eq!(app.tabs.len(), 1);
            app.request_open_path(file1.clone(), window, cx);
            assert_eq!(app.tabs.len(), 1);
            assert_eq!(app.tab().document.name(), "first.md");

            // Opening a second file creates a new tab in the same window
            app.request_open_path(file2.clone(), window, cx);
            assert_eq!(app.tabs.len(), 2);
            assert_eq!(app.active_tab, 1);
            assert_eq!(app.tab().document.name(), "second.md");

            // Re-opening file1 switches to existing tab without duplicating
            app.request_open_path(file1.clone(), window, cx);
            assert_eq!(app.tabs.len(), 2);
            assert_eq!(app.active_tab, 0);
            assert_eq!(app.tab().document.name(), "first.md");

            // Dirty tab close asks confirmation; clean background tab unaffected
            app.tab_mut().document.text.push_str("\n未保存");
            let first_id = app.tab().id;
            app.request_close_tab_by_id(first_id, window, cx);
            assert!(matches!(
                app.pending_unsaved,
                Some(PendingAction::CloseTab(id)) if id == first_id
            ));
            app.pending_unsaved = None;

            // Closing window activates the dirty tab even if user switched away
            app.activate_tab(1, Some(window), cx);
            app.request_close_window(window, cx);
            assert_eq!(app.active_tab, 0);
            assert!(matches!(
                app.pending_unsaved,
                Some(PendingAction::CloseWindow)
            ));
            app.pending_unsaved = None;

            // Ctrl+T adds a blank Edit tab in current window
            app.new_tab_in_window(window, cx);
            assert_eq!(app.tabs.len(), 3);
            assert_eq!(app.tab().mode, ViewMode::Edit);

            // Ctrl+N spawns an independent window
            app.request_new_document(window, cx);
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert!(cx.windows().len() >= 2);
        });
    }

    #[gpui::test]
    fn recent_disable_clears_and_stops_recording(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("recent.md");
        fs::write(&file, "# Recent\n").unwrap();

        let (view, cx) = cx.add_window_view(|window, cx| {
            MarkItApp::new_with_mode(None, ViewMode::Read, window, cx)
        });
        view.update_in(cx, |app, window, cx| {
            app.request_open_path(file.clone(), window, cx);
            assert_eq!(app.recent.paths.len(), 1);

            app.clear_recent_files(cx);
            assert!(app.recent.paths.is_empty());

            app.toggle_recent_enabled(cx);
            assert!(!app.settings.recent_enabled);

            app.new_tab_in_window(window, cx);
            app.load_file_into_tab(app.active_tab, &file, Some(window), cx);
            assert!(app.recent.paths.is_empty());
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
            app.tab_mut().selection = DocSelection {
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
