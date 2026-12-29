#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod assoc;
mod document;
mod editor;
mod math;
mod media;
mod mermaid;
mod pdf;
mod reader;
mod recent;
mod selection;
mod settings;
mod syntax;
mod theme;
mod ui;

use editor::{
    EditorBackspace, EditorCopy, EditorCut, EditorDelete, EditorDown, EditorEnd, EditorEnter,
    EditorHome, EditorLeft, EditorPageDown, EditorPageUp, EditorPaste, EditorRedo, EditorRight,
    EditorSelectAll, EditorSelectDown, EditorSelectEnd, EditorSelectHome, EditorSelectLeft,
    EditorSelectRight, EditorSelectUp, EditorTab, EditorUndo, EditorUp,
};
use futures::StreamExt;
use gpui::{App, Application, KeyBinding, Platform};
use std::{path::PathBuf, rc::Rc};
#[cfg(target_os = "macos")]
use ui::AppQuit;
use ui::{
    AppCloseTab, AppCopySelection, AppEscape, AppExportPdf, AppFind, AppNew, AppNewTab,
    AppNextTab, AppOpen, AppPrevTab, AppResetZoom, AppSave, AppSaveAs, AppToggleEdit,
    AppToggleOutline, AppToggleSplit, AppZoomIn, AppZoomOut, ViewMode,
    modals::{FindBackspace, FindEnter, FindEscape, FindPaste, FindSelectAll},
    open_markit_window,
};

fn build_platform() -> Rc<dyn Platform> {
    #[cfg(target_os = "windows")]
    {
        Rc::new(
            gpui_platform_windows::WindowsPlatform::new(false)
                .expect("failed to initialize Windows platform"),
        )
    }
    #[cfg(target_os = "macos")]
    {
        Rc::new(gpui_platform_macos::MacPlatform::new(false))
    }
    #[cfg(all(
        any(target_os = "linux", target_os = "freebsd"),
        not(target_env = "ohos")
    ))]
    {
        gpui_platform_linux::current_platform(false)
    }
}

fn register_keybindings(cx: &mut App) {
    let mut bindings = vec![
        KeyBinding::new("escape", AppEscape, None),
        KeyBinding::new("backspace", EditorBackspace, Some("SourceEditor")),
        KeyBinding::new("delete", EditorDelete, Some("SourceEditor")),
        KeyBinding::new("enter", EditorEnter, Some("SourceEditor")),
        KeyBinding::new("tab", EditorTab, Some("SourceEditor")),
        KeyBinding::new("left", EditorLeft, Some("SourceEditor")),
        KeyBinding::new("right", EditorRight, Some("SourceEditor")),
        KeyBinding::new("up", EditorUp, Some("SourceEditor")),
        KeyBinding::new("down", EditorDown, Some("SourceEditor")),
        KeyBinding::new("shift-left", EditorSelectLeft, Some("SourceEditor")),
        KeyBinding::new("shift-right", EditorSelectRight, Some("SourceEditor")),
        KeyBinding::new("shift-up", EditorSelectUp, Some("SourceEditor")),
        KeyBinding::new("shift-down", EditorSelectDown, Some("SourceEditor")),
        KeyBinding::new("home", EditorHome, Some("SourceEditor")),
        KeyBinding::new("end", EditorEnd, Some("SourceEditor")),
        KeyBinding::new("shift-home", EditorSelectHome, Some("SourceEditor")),
        KeyBinding::new("shift-end", EditorSelectEnd, Some("SourceEditor")),
        KeyBinding::new("pageup", EditorPageUp, Some("SourceEditor")),
        KeyBinding::new("pagedown", EditorPageDown, Some("SourceEditor")),
        KeyBinding::new("backspace", FindBackspace, Some("FindInput")),
        KeyBinding::new("enter", FindEnter, Some("FindInput")),
        KeyBinding::new("escape", FindEscape, Some("FindInput")),
    ];

    #[cfg(target_os = "macos")]
    bindings.extend([
        KeyBinding::new("cmd-t", AppNewTab, None),
        KeyBinding::new("cmd-w", AppCloseTab, None),
        KeyBinding::new("ctrl-tab", AppNextTab, None),
        KeyBinding::new("ctrl-shift-tab", AppPrevTab, None),
        KeyBinding::new("cmd-n", AppNew, None),
        KeyBinding::new("cmd-o", AppOpen, None),
        KeyBinding::new("cmd-s", AppSave, None),
        KeyBinding::new("cmd-shift-s", AppSaveAs, None),
        KeyBinding::new("cmd-shift-p", AppExportPdf, None),
        KeyBinding::new("cmd-f", AppFind, None),
        KeyBinding::new("cmd-e", AppToggleEdit, None),
        KeyBinding::new("cmd-shift-e", AppToggleSplit, None),
        KeyBinding::new("cmd-b", AppToggleOutline, None),
        KeyBinding::new("cmd-0", AppResetZoom, None),
        KeyBinding::new("cmd-=", AppZoomIn, None),
        KeyBinding::new("cmd--", AppZoomOut, None),
        KeyBinding::new("cmd-c", AppCopySelection, Some("MarkIt")),
        KeyBinding::new("cmd-q", AppQuit, None),
        KeyBinding::new("cmd-a", EditorSelectAll, Some("SourceEditor")),
        KeyBinding::new("cmd-c", EditorCopy, Some("SourceEditor")),
        KeyBinding::new("cmd-x", EditorCut, Some("SourceEditor")),
        KeyBinding::new("cmd-v", EditorPaste, Some("SourceEditor")),
        KeyBinding::new("cmd-z", EditorUndo, Some("SourceEditor")),
        KeyBinding::new("cmd-shift-z", EditorRedo, Some("SourceEditor")),
        KeyBinding::new("cmd-a", FindSelectAll, Some("FindInput")),
        KeyBinding::new("cmd-v", FindPaste, Some("FindInput")),
    ]);

    #[cfg(not(target_os = "macos"))]
    bindings.extend([
        KeyBinding::new("ctrl-t", AppNewTab, None),
        KeyBinding::new("ctrl-w", AppCloseTab, None),
        KeyBinding::new("ctrl-tab", AppNextTab, None),
        KeyBinding::new("ctrl-shift-tab", AppPrevTab, None),
        KeyBinding::new("ctrl-n", AppNew, None),
        KeyBinding::new("ctrl-o", AppOpen, None),
        KeyBinding::new("ctrl-s", AppSave, None),
        KeyBinding::new("ctrl-shift-s", AppSaveAs, None),
        KeyBinding::new("ctrl-shift-p", AppExportPdf, None),
        KeyBinding::new("ctrl-f", AppFind, None),
        KeyBinding::new("ctrl-e", AppToggleEdit, None),
        KeyBinding::new("ctrl-shift-e", AppToggleSplit, None),
        KeyBinding::new("ctrl-b", AppToggleOutline, None),
        KeyBinding::new("ctrl-0", AppResetZoom, None),
        KeyBinding::new("ctrl-=", AppZoomIn, None),
        KeyBinding::new("ctrl--", AppZoomOut, None),
        KeyBinding::new("ctrl-c", AppCopySelection, Some("MarkIt")),
        KeyBinding::new("ctrl-a", EditorSelectAll, Some("SourceEditor")),
        KeyBinding::new("ctrl-c", EditorCopy, Some("SourceEditor")),
        KeyBinding::new("ctrl-x", EditorCut, Some("SourceEditor")),
        KeyBinding::new("ctrl-v", EditorPaste, Some("SourceEditor")),
        KeyBinding::new("ctrl-z", EditorUndo, Some("SourceEditor")),
        KeyBinding::new("ctrl-y", EditorRedo, Some("SourceEditor")),
        KeyBinding::new("ctrl-shift-z", EditorRedo, Some("SourceEditor")),
        KeyBinding::new("ctrl-a", FindSelectAll, Some("FindInput")),
        KeyBinding::new("ctrl-v", FindPaste, Some("FindInput")),
    ]);

    cx.bind_keys(bindings);
}

fn main() {
    let initial_path = std::env::args_os().nth(1).map(PathBuf::from);
    let app = Application::with_platform(build_platform());
    let (url_tx, mut url_rx) = futures::channel::mpsc::unbounded::<String>();

    app.on_open_urls(move |urls| {
        for url in urls {
            let _ = url_tx.unbounded_send(url);
        }
    });

    app.run(move |cx: &mut App| {
        register_keybindings(cx);
        cx.on_window_closed(|cx, _| {
            #[cfg(not(target_os = "macos"))]
            if cx.windows().is_empty() {
                cx.quit();
            }
            let _ = cx;
        })
        .detach();

        open_markit_window(initial_path.clone(), ViewMode::Read, cx);

        cx.spawn(async move |cx| {
            while let Some(url) = url_rx.next().await {
                let _ = cx.update(|cx| {
                    ui::MarkItApp::open_url_path_global(&url, cx);
                });
            }
        })
        .detach();
    });
}
