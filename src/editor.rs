use crate::{syntax::SyntaxCache, theme::ResolvedTheme, ui::scrollbar::{ScrollbarDrag, render_vertical_scrollbar}};
use gpui::{
    App, AvailableSpace, Bounds, ClipboardItem, Context, CursorStyle, Element, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable,
    FontStyle, FontWeight, GlobalElementId, InspectorElementId, LayoutId, ListAlignment,
    ListOffset, ListScrollEvent, ListState, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PaintQuad, Pixels, Point, Render, SharedString, Style, TextAlign, TextRun,
    UTF16Selection, UnderlineStyle, Window, WrappedLine, actions, div, fill, list, point,
    prelude::*, px, relative, size,
};
use std::{cell::RefCell, collections::HashMap, ops::Range, rc::Rc};
use unicode_segmentation::UnicodeSegmentation;

actions!(
    markit_editor,
    [
        EditorBackspace,
        EditorDelete,
        EditorEnter,
        EditorTab,
        EditorLeft,
        EditorRight,
        EditorUp,
        EditorDown,
        EditorSelectLeft,
        EditorSelectRight,
        EditorSelectUp,
        EditorSelectDown,
        EditorHome,
        EditorEnd,
        EditorSelectHome,
        EditorSelectEnd,
        EditorPageUp,
        EditorPageDown,
        EditorSelectAll,
        EditorCopy,
        EditorCut,
        EditorPaste,
        EditorUndo,
        EditorRedo,
    ]
);

#[derive(Clone, Debug)]
pub enum EditorEvent {
    Changed,
    ContextMenu(Point<Pixels>),
}

#[derive(Clone)]
struct EditSnapshot {
    text: String,
    selected_range: Range<usize>,
    selection_reversed: bool,
}

const MAX_UNDO_STEPS: usize = 200;

pub struct SourceEditor {
    pub focus_handle: FocusHandle,
    text: String,
    line_starts: Vec<usize>,
    pub selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    undo_stack: Vec<EditSnapshot>,
    redo_stack: Vec<EditSnapshot>,
    syntax_cache: SyntaxCache,
    pub list_state: ListState,
    theme: ResolvedTheme,
    zoom: f32,
    is_selecting: bool,
    scrollbar_drag: ScrollbarDrag,
    line_layouts: Rc<RefCell<HashMap<usize, (Option<WrappedLine>, Bounds<Pixels>)>>>,
    viewport_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
}

impl EventEmitter<EditorEvent> for SourceEditor {}

impl Focusable for SourceEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl SourceEditor {
    pub fn new(theme: ResolvedTheme, zoom: f32, cx: &mut Context<Self>) -> Self {
        let list_state = ListState::new(1, ListAlignment::Top, px(260.0));
        Self {
            focus_handle: cx.focus_handle(),
            text: String::new(),
            line_starts: vec![0],
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            syntax_cache: SyntaxCache::default(),
            list_state,
            theme,
            zoom,
            is_selecting: false,
            scrollbar_drag: ScrollbarDrag::default(),
            line_layouts: Rc::new(RefCell::new(HashMap::new())),
            viewport_bounds: Rc::new(RefCell::new(None)),
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    #[cfg(test)]
    pub fn line_count(&self) -> usize {
        self.line_starts.len()
    }

    pub fn remeasure(&mut self, cx: &mut Context<Self>) {
        self.line_layouts.borrow_mut().clear();
        self.list_state.remeasure();
        cx.notify();
    }

    pub fn set_document(&mut self, text: String, cx: &mut Context<Self>) {
        self.text = text;
        self.line_starts = compute_line_starts(&self.text);
        self.selected_range = 0..0;
        self.selection_reversed = false;
        self.marked_range = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.syntax_cache.invalidate_from(0);
        self.syntax_cache
            .sync_lines(&self.text, &self.line_starts, 0, true);
        self.line_layouts.borrow_mut().clear();
        self.list_state.reset(self.line_starts.len());
        cx.notify();
    }

    pub fn apply_theme_and_zoom(
        &mut self,
        theme: ResolvedTheme,
        zoom: f32,
        cx: &mut Context<Self>,
    ) {
        let lh_changed =
            (editor_line_height(&self.theme, self.zoom) - editor_line_height(&theme, zoom)).abs()
                > px(0.1);
        let font_changed = self.theme.mono_font != theme.mono_font
            || self
                .theme
                .mono_fallbacks
                .as_ref()
                .map(|f| f.fallback_list())
                != theme.mono_fallbacks.as_ref().map(|f| f.fallback_list())
            || self.theme.syntax.is_dark != theme.syntax.is_dark
            || (self.theme.code_size - theme.code_size).abs() > 0.01;
        self.theme = theme;
        self.zoom = zoom;
        self.line_layouts.borrow_mut().clear();
        if font_changed {
            self.syntax_cache.invalidate_from(0);
        }
        if lh_changed || font_changed {
            self.list_state.remeasure();
        }
        cx.notify();
    }

    pub fn set_scroll_handler(
        &self,
        handler: impl FnMut(&ListScrollEvent, &mut Window, &mut App) + 'static,
    ) {
        self.list_state.set_scroll_handler(handler);
    }

    pub fn top_visible_byte(&self) -> usize {
        let top = self.list_state.logical_scroll_top();
        if top.item_ix == 0 && top.offset_in_item >= px(-0.5) {
            return 0;
        }
        let max_off = f32::from(self.list_state.max_offset_for_scrollbar().y);
        let cur_off = -f32::from(self.list_state.scroll_px_offset_for_scrollbar().y);
        if max_off > 1.0 && cur_off >= max_off - 1.5 {
            return self.text.len();
        }
        self.line_starts
            .get(top.item_ix)
            .copied()
            .unwrap_or(self.text.len())
    }

    pub fn scroll_to_byte(&mut self, byte: usize, move_cursor: bool, cx: &mut Context<Self>) {
        let clamped = self.clamp_boundary(byte);
        let line_ix = self.line_for_byte(clamped);
        if move_cursor {
            self.selected_range = clamped..clamped;
            self.selection_reversed = false;
        }
        if clamped == 0 {
            self.list_state.scroll_to(ListOffset {
                item_ix: 0,
                offset_in_item: px(0.0),
            });
        } else {
            self.list_state.scroll_to(ListOffset {
                item_ix: line_ix,
                offset_in_item: px(0.0),
            });
        }
        cx.notify();
    }

    pub fn copy_selection(&self, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            let slice = self.text[self.selected_range.clone()].to_owned();
            cx.write_to_clipboard(ClipboardItem::new_string(slice));
        }
    }

    pub fn cut_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            let slice = self.text[self.selected_range.clone()].to_owned();
            cx.write_to_clipboard(ClipboardItem::new_string(slice));
            self.replace_text_in_range(None, "", window, cx);
        }
    }

    pub fn paste_clipboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let normalized = text.replace("\r\n", "\n");
            self.replace_text_in_range(None, &normalized, window, cx);
        }
    }

    pub fn select_all_text(&mut self, cx: &mut Context<Self>) {
        self.selected_range = 0..self.text.len();
        self.selection_reversed = false;
        cx.notify();
    }

    fn line_for_byte(&self, byte: usize) -> usize {
        self.line_starts
            .partition_point(|&start| start <= byte)
            .saturating_sub(1)
    }

    fn line_bounds_bytes(&self, line_ix: usize) -> Range<usize> {
        let start = self.line_starts[line_ix];
        let raw_end = self
            .line_starts
            .get(line_ix + 1)
            .copied()
            .unwrap_or(self.text.len());
        let end = if line_ix + 1 < self.line_starts.len() {
            self.text[start..raw_end]
                .strip_suffix('\n')
                .map(|s| start + s.len())
                .unwrap_or(raw_end)
        } else {
            raw_end
        };
        start..end
    }

    fn clamp_boundary(&self, mut offset: usize) -> usize {
        offset = offset.min(self.text.len());
        while offset > 0 && !self.text.is_char_boundary(offset) {
            offset -= 1;
        }
        offset
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn push_undo(&mut self) {
        self.undo_stack.push(EditSnapshot {
            text: self.text.clone(),
            selected_range: self.selected_range.clone(),
            selection_reversed: self.selection_reversed,
        });
        if self.undo_stack.len() > MAX_UNDO_STEPS {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    fn apply_edit(&mut self, range: Range<usize>, new_text: &str, cx: &mut Context<Self>) {
        let dirty_line = self.line_for_byte(range.start);
        let old_count = self.line_starts.len();
        self.text.replace_range(range.clone(), new_text);
        self.line_starts = compute_line_starts(&self.text);
        let new_count = self.line_starts.len();
        self.syntax_cache.invalidate_from(dirty_line);
        self.syntax_cache.sync_lines(
            &self.text,
            &self.line_starts,
            dirty_line,
            new_count != old_count,
        );
        if new_count != old_count {
            let scroll = self.list_state.logical_scroll_top();
            self.list_state.reset(new_count);
            self.list_state.scroll_to(scroll);
        } else {
            self.list_state.remeasure_items(dirty_line..dirty_line + 1);
        }
        let cursor = range.start + new_text.len();
        self.selected_range = cursor..cursor;
        self.selection_reversed = false;
        self.reveal_cursor();
        cx.emit(EditorEvent::Changed);
        cx.notify();
    }

    fn reveal_cursor(&self) {
        let line_ix = self.line_for_byte(self.cursor_offset());
        self.list_state.scroll_to_reveal_item(line_ix);
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let offset = self.clamp_boundary(offset);
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        self.reveal_cursor();
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let offset = self.clamp_boundary(offset);
        if self.selection_reversed {
            self.selected_range.start = offset;
        } else {
            self.selected_range.end = offset;
        }
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        self.reveal_cursor();
        cx.notify();
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.text[..offset]
            .grapheme_indices(true)
            .next_back()
            .map(|(ix, _)| ix)
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.text[offset..]
            .grapheme_indices(true)
            .nth(1)
            .map(|(ix, _)| offset + ix)
            .unwrap_or(self.text.len())
    }

    fn vertical_move(&mut self, delta: isize, select: bool, cx: &mut Context<Self>) {
        let cursor = self.cursor_offset();
        let line_ix = self.line_for_byte(cursor);
        let line_range = self.line_bounds_bytes(line_ix);
        let target_line = (line_ix as isize + delta)
            .clamp(0, self.line_starts.len().saturating_sub(1) as isize) as usize;
        if target_line == line_ix {
            let dest = if delta < 0 { 0 } else { self.text.len() };
            if select {
                self.select_to(dest, cx);
            } else {
                self.move_to(dest, cx);
            }
            return;
        }
        let target_range = self.line_bounds_bytes(target_line);
        let col_chars = self.text[line_range.start..cursor].chars().count();
        let mut target_offset = target_range.start;
        for (seen, (rel, ch)) in self.text[target_range.clone()].char_indices().enumerate() {
            if seen >= col_chars {
                break;
            }
            target_offset = target_range.start + rel + ch.len_utf8();
        }
        if select {
            self.select_to(target_offset, cx);
        } else {
            self.move_to(target_offset, cx);
        }
    }

    fn byte_for_point(&self, pos: Point<Pixels>) -> usize {
        let lh = editor_line_height(&self.theme, self.zoom);
        let layouts = self.line_layouts.borrow();
        let mut closest: Option<(usize, usize, f32)> = None;
        for (&line_ix, (wrapped_opt, bounds)) in layouts.iter() {
            let line_range = self.line_bounds_bytes(line_ix);
            let local_pt = point(
                (pos.x - bounds.left()).max(px(0.0)),
                (pos.y - bounds.top()).max(px(0.0)),
            );
            let byte_in_line = if let Some(wrapped) = wrapped_opt {
                match wrapped.closest_index_for_position(local_pt, lh) {
                    Ok(ix) | Err(ix) => ix.min(line_range.len()),
                }
            } else {
                0
            };
            if pos.y >= bounds.top() && pos.y <= bounds.bottom() {
                return self.clamp_boundary(line_range.start + byte_in_line);
            }
            let dy = if pos.y < bounds.top() {
                f32::from(bounds.top() - pos.y)
            } else {
                f32::from(pos.y - bounds.bottom())
            };
            if closest.is_none_or(|(best_line, _, best)| {
                (dy - best).abs() > 0.01 && dy < best
                    || (dy - best).abs() <= 0.01 && line_ix < best_line
            }) {
                closest = Some((
                    line_ix,
                    self.clamp_boundary(line_range.start + byte_in_line),
                    dy,
                ));
            }
        }
        closest.map(|(_, b, _)| b).unwrap_or(self.cursor_offset())
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let offset = offset.min(self.text.len());
        self.text[..offset].encode_utf16().count()
    }

    fn offset_from_utf16(&self, utf16: usize) -> usize {
        let mut seen = 0usize;
        for (ix, ch) in self.text.char_indices() {
            if seen >= utf16 {
                return ix;
            }
            seen += ch.len_utf16();
        }
        self.text.len()
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range.start)..self.offset_from_utf16(range.end)
    }

    fn on_backspace(&mut self, _: &EditorBackspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            if self.selected_range.start == 0 {
                return;
            }
            let prev = self.previous_boundary(self.selected_range.start);
            self.selected_range = prev..self.selected_range.end;
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn on_delete(&mut self, _: &EditorDelete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            if self.selected_range.end >= self.text.len() {
                return;
            }
            let next = self.next_boundary(self.selected_range.end);
            self.selected_range = self.selected_range.start..next;
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn on_enter(&mut self, _: &EditorEnter, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_text_in_range(None, "\n", window, cx);
    }

    fn on_tab(&mut self, _: &EditorTab, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_text_in_range(None, "    ", window, cx);
    }

    fn on_left(&mut self, _: &EditorLeft, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), cx);
        } else {
            self.move_to(self.selected_range.start, cx);
        }
    }

    fn on_right(&mut self, _: &EditorRight, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.cursor_offset()), cx);
        } else {
            self.move_to(self.selected_range.end, cx);
        }
    }

    fn on_select_left(&mut self, _: &EditorSelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), cx);
    }

    fn on_select_right(&mut self, _: &EditorSelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor_offset()), cx);
    }

    fn on_up(&mut self, _: &EditorUp, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical_move(-1, false, cx);
    }

    fn on_down(&mut self, _: &EditorDown, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical_move(1, false, cx);
    }

    fn on_select_up(&mut self, _: &EditorSelectUp, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical_move(-1, true, cx);
    }

    fn on_select_down(&mut self, _: &EditorSelectDown, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical_move(1, true, cx);
    }

    fn on_home(&mut self, _: &EditorHome, _: &mut Window, cx: &mut Context<Self>) {
        let line = self.line_for_byte(self.cursor_offset());
        self.move_to(self.line_bounds_bytes(line).start, cx);
    }

    fn on_end(&mut self, _: &EditorEnd, _: &mut Window, cx: &mut Context<Self>) {
        let line = self.line_for_byte(self.cursor_offset());
        self.move_to(self.line_bounds_bytes(line).end, cx);
    }

    fn on_select_home(&mut self, _: &EditorSelectHome, _: &mut Window, cx: &mut Context<Self>) {
        let line = self.line_for_byte(self.cursor_offset());
        self.select_to(self.line_bounds_bytes(line).start, cx);
    }

    fn on_select_end(&mut self, _: &EditorSelectEnd, _: &mut Window, cx: &mut Context<Self>) {
        let line = self.line_for_byte(self.cursor_offset());
        self.select_to(self.line_bounds_bytes(line).end, cx);
    }

    fn on_page_up(&mut self, _: &EditorPageUp, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical_move(-20, false, cx);
    }

    fn on_page_down(&mut self, _: &EditorPageDown, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical_move(20, false, cx);
    }

    fn on_select_all(&mut self, _: &EditorSelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.select_all_text(cx);
    }

    fn on_copy(&mut self, _: &EditorCopy, _: &mut Window, cx: &mut Context<Self>) {
        self.copy_selection(cx);
    }

    fn on_cut(&mut self, _: &EditorCut, window: &mut Window, cx: &mut Context<Self>) {
        self.cut_selection(window, cx);
    }

    fn on_paste(&mut self, _: &EditorPaste, window: &mut Window, cx: &mut Context<Self>) {
        self.paste_clipboard(window, cx);
    }

    fn on_undo(&mut self, _: &EditorUndo, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(prev) = self.undo_stack.pop() {
            self.redo_stack.push(EditSnapshot {
                text: self.text.clone(),
                selected_range: self.selected_range.clone(),
                selection_reversed: self.selection_reversed,
            });
            self.text = prev.text;
            self.line_starts = compute_line_starts(&self.text);
            self.selected_range = prev.selected_range;
            self.selection_reversed = prev.selection_reversed;
            self.marked_range = None;
            self.syntax_cache.invalidate_from(0);
            self.syntax_cache
                .sync_lines(&self.text, &self.line_starts, 0, true);
            self.line_layouts.borrow_mut().clear();
            self.list_state.reset(self.line_starts.len());
            self.reveal_cursor();
            cx.emit(EditorEvent::Changed);
            cx.notify();
        }
    }

    fn on_redo(&mut self, _: &EditorRedo, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(next) = self.redo_stack.pop() {
            self.undo_stack.push(EditSnapshot {
                text: self.text.clone(),
                selected_range: self.selected_range.clone(),
                selection_reversed: self.selection_reversed,
            });
            self.text = next.text;
            self.line_starts = compute_line_starts(&self.text);
            self.selected_range = next.selected_range;
            self.selection_reversed = next.selection_reversed;
            self.marked_range = None;
            self.syntax_cache.invalidate_from(0);
            self.syntax_cache
                .sync_lines(&self.text, &self.line_starts, 0, true);
            self.line_layouts.borrow_mut().clear();
            self.list_state.reset(self.line_starts.len());
            self.reveal_cursor();
            cx.emit(EditorEvent::Changed);
            cx.notify();
        }
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        let pos = self.byte_for_point(event.position);
        if event.click_count >= 2 {
            let line = self.line_bounds_bytes(self.line_for_byte(pos));
            let s = &self.text[line.clone()];
            let rel = pos.saturating_sub(line.start);
            let start = s[..rel]
                .char_indices()
                .rev()
                .take_while(|(_, c)| c.is_alphanumeric() || *c == '_')
                .last()
                .map(|(i, _)| line.start + i)
                .unwrap_or(pos);
            let end = s[rel..]
                .char_indices()
                .take_while(|(_, c)| c.is_alphanumeric() || *c == '_')
                .last()
                .map(|(i, c)| line.start + rel + i + c.len_utf8())
                .unwrap_or(pos);
            self.selected_range = start..end;
            self.selection_reversed = false;
            self.is_selecting = false;
            cx.notify();
            return;
        }
        self.is_selecting = true;
        if event.modifiers.shift {
            self.select_to(pos, cx);
        } else {
            self.move_to(pos, cx);
        }
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.scrollbar_drag.active {
            if self
                .scrollbar_drag
                .update_drag(&self.list_state, event.position.y)
            {
                cx.notify();
            }
            return;
        }
        if self.is_selecting {
            if event.pressed_button != Some(MouseButton::Left) {
                self.is_selecting = false;
                return;
            }
            let pos = self.byte_for_point(event.position);
            self.select_to(pos, cx);
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.scrollbar_drag.active {
            self.scrollbar_drag.active = false;
            self.list_state.scrollbar_drag_ended();
            cx.notify();
        }
        self.is_selecting = false;
    }

    fn on_right_click(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        if self.selected_range.is_empty() {
            let pos = self.byte_for_point(event.position);
            self.selected_range = pos..pos;
        }
        cx.emit(EditorEvent::ContextMenu(event.position));
    }
}

impl EntityInputHandler for SourceEditor {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        let start = self.clamp_boundary(range.start);
        let end = self.clamp_boundary(range.end);
        actual_range.replace(self.range_to_utf16(&(start..end)));
        Some(self.text[start..end].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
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
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());
        let start = self.clamp_boundary(range.start);
        let end = self.clamp_boundary(range.end.max(start));
        self.push_undo();
        self.marked_range = None;
        self.apply_edit(start..end, new_text, cx);
        window.notify_text_input_changed(&self.focus_handle);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());
        let start = self.clamp_boundary(range.start);
        let end = self.clamp_boundary(range.end.max(start));
        self.push_undo();
        self.apply_edit(start..end, new_text, cx);
        if !new_text.is_empty() {
            self.marked_range = Some(start..start + new_text.len());
        } else {
            self.marked_range = None;
        }
        let insertion_utf16 = self.offset_to_utf16(start);
        let inserted_utf16 = new_text.encode_utf16().count();
        self.selected_range = new_selected_range_utf16
            .map(|sel| {
                self.range_from_utf16(
                    &(insertion_utf16 + sel.start.min(inserted_utf16)
                        ..insertion_utf16 + sel.end.min(inserted_utf16)),
                )
            })
            .unwrap_or_else(|| start + new_text.len()..start + new_text.len());
        self.selection_reversed = false;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let lh = editor_line_height(&self.theme, self.zoom);
        let range = self.range_from_utf16(&range_utf16);
        let line_ix = self.line_for_byte(range.start);
        let layouts = self.line_layouts.borrow();
        if let Some((wrapped_opt, line_bounds)) = layouts.get(&line_ix) {
            let line_start = self.line_starts[line_ix];
            if let Some(wrapped) = wrapped_opt {
                let local_start = range.start.saturating_sub(line_start).min(wrapped.len());
                let local_end = range.end.saturating_sub(line_start).min(wrapped.len());
                if let Some(p0) = wrapped.position_for_index(local_start, lh) {
                    let p1 = wrapped.position_for_index(local_end, lh).unwrap_or(p0);
                    return Some(Bounds::from_corners(
                        point(line_bounds.left() + p0.x, line_bounds.top() + p0.y),
                        point(
                            line_bounds.left() + p1.x + px(1.0),
                            line_bounds.top() + p1.y + lh,
                        ),
                    ));
                }
            } else {
                return Some(Bounds::new(line_bounds.origin, size(px(2.0), lh)));
            }
        }
        Some(Bounds::new(bounds.origin, size(px(2.0), lh)))
    }

    fn character_index_for_point(
        &mut self,
        pt: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.offset_to_utf16(self.byte_for_point(pt)))
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = self.range_from_utf16(&range_utf16);
        let start = self.clamp_boundary(range.start);
        let end = self.clamp_boundary(range.end.max(start));
        self.selected_range = start..end;
        self.selection_reversed = false;
        cx.notify();
    }
}

struct InputHostElement {
    editor: Entity<SourceEditor>,
}

impl Element for InputHostElement {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.position = gpui::Position::Absolute;
        style.inset = gpui::Edges::all(px(0.0).into());
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.editor.read(cx).focus_handle.clone();
        *self.editor.read(cx).viewport_bounds.borrow_mut() = Some(bounds);
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.editor.clone()),
            cx,
        );
    }
}

struct EditorLineElement {
    line_ix: usize,
    text: SharedString,
    font_size: Pixels,
    line_height: Pixels,
    runs: Vec<TextRun>,
    selection_local: Option<Range<usize>>,
    cursor_local: Option<usize>,
    marked_local: Option<Range<usize>>,
    selection_bg: gpui::Hsla,
    caret_color: gpui::Hsla,
    is_focused: bool,
    layouts: Rc<RefCell<HashMap<usize, (Option<WrappedLine>, Bounds<Pixels>)>>>,
    cached_wrap: Rc<RefCell<Option<(Pixels, WrappedLine)>>>,
}

struct LinePrepaint {
    wrapped: Option<WrappedLine>,
    selections: Vec<PaintQuad>,
    cursor: Option<PaintQuad>,
}

impl Element for EditorLineElement {
    type RequestLayoutState = ();
    type PrepaintState = LinePrepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        let text = self.text.clone();
        let font_size = self.font_size;
        let line_height = self.line_height;
        let mut runs = self.runs.clone();
        if let Some(marked) = &self.marked_local {
            runs = apply_underline_range(runs, marked.clone(), self.caret_color);
        }
        let cache = self.cached_wrap.clone();
        let layout_id = window.request_measured_layout(style, move |known, avail, window, _cx| {
            let wrap_w = known
                .width
                .or_else(|| match avail.width {
                    AvailableSpace::Definite(w) => Some(w),
                    _ => None,
                })
                .unwrap_or(px(640.0))
                .max(px(80.0));
            if text.is_empty() {
                *cache.borrow_mut() = None;
                return size(wrap_w, line_height);
            }
            let wrapped = window
                .text_system()
                .shape_text(text.clone(), font_size, &runs, Some(wrap_w), None)
                .ok()
                .and_then(|mut lines| lines.drain(..).next());
            let rows = wrapped
                .as_ref()
                .map(|w| w.wrap_boundaries().len() + 1)
                .unwrap_or(1);
            if let Some(w) = wrapped {
                *cache.borrow_mut() = Some((wrap_w, w));
            } else {
                *cache.borrow_mut() = None;
            }
            size(wrap_w, line_height * rows as f32)
        });
        let _ = cx;
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        _cx: &mut App,
    ) -> LinePrepaint {
        let wrap_w = bounds.size.width.max(px(80.0));
        let wrapped = if self.text.is_empty() {
            None
        } else {
            let cached = self.cached_wrap.borrow_mut().take();
            match cached {
                Some((cw, w)) if (f32::from(cw) - f32::from(wrap_w)).abs() < 0.75 => Some(w),
                _ => {
                    let mut runs = self.runs.clone();
                    if let Some(marked) = &self.marked_local {
                        runs = apply_underline_range(runs, marked.clone(), self.caret_color);
                    }
                    window
                        .text_system()
                        .shape_text(self.text.clone(), self.font_size, &runs, Some(wrap_w), None)
                        .ok()
                        .and_then(|mut lines| lines.drain(..).next())
                }
            }
        };

        let mut selections = Vec::new();
        if let Some(sel) = &self.selection_local {
            if let Some(w) = &wrapped {
                let mut sub_start = 0usize;
                let mut sub_ends: Vec<usize> = w
                    .wrap_boundaries()
                    .iter()
                    .map(|b| w.runs()[b.run_ix].glyphs[b.glyph_ix].index)
                    .collect();
                sub_ends.push(self.text.len());
                for (row_ix, sub_end) in sub_ends.into_iter().enumerate() {
                    let a = sel.start.max(sub_start);
                    let b = sel.end.min(sub_end);
                    if a < b {
                        let p0 = w
                            .position_for_index(a, self.line_height)
                            .unwrap_or(point(px(0.0), self.line_height * row_ix as f32));
                        let p1 = w
                            .position_for_index(b, self.line_height)
                            .unwrap_or(point(wrap_w, p0.y));
                        let x0 = bounds.left() + p0.x;
                        let x1 = if p1.y > p0.y {
                            bounds.right()
                        } else {
                            bounds.left() + p1.x
                        };
                        let width = (x1 - x0).max(px(6.0));
                        selections.push(fill(
                            Bounds::new(
                                point(x0, bounds.top() + self.line_height * row_ix as f32),
                                size(width, self.line_height),
                            ),
                            self.selection_bg,
                        ));
                    }
                    sub_start = sub_end;
                }
            } else {
                selections.push(fill(
                    Bounds::new(bounds.origin, size(px(6.0), self.line_height)),
                    self.selection_bg,
                ));
            }
        }

        let cursor = if self.is_focused {
            self.cursor_local.map(|local| {
                let rel = wrapped
                    .as_ref()
                    .and_then(|w| w.position_for_index(local.min(self.text.len()), self.line_height))
                    .unwrap_or(point(px(0.0), px(0.0)));
                fill(
                    Bounds::new(
                        point(bounds.left() + rel.x, bounds.top() + rel.y + px(1.0)),
                        size(px(1.8), self.line_height - px(2.0)),
                    ),
                    self.caret_color,
                )
            })
        } else {
            None
        };

        LinePrepaint {
            wrapped,
            selections,
            cursor,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        prepaint: &mut LinePrepaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(w) = &prepaint.wrapped {
            let _ = w.paint_background(
                bounds.origin,
                self.line_height,
                TextAlign::Left,
                Some(bounds),
                window,
                cx,
            );
        }
        for quad in prepaint.selections.drain(..) {
            window.paint_quad(quad);
        }
        if let Some(w) = &prepaint.wrapped {
            let _ = w.paint(
                bounds.origin,
                self.line_height,
                TextAlign::Left,
                Some(bounds),
                window,
                cx,
            );
        }
        if let Some(quad) = prepaint.cursor.take() {
            window.paint_quad(quad);
        }
        self.layouts
            .borrow_mut()
            .insert(self.line_ix, (prepaint.wrapped.take(), bounds));
    }
}

fn apply_underline_range(
    runs: Vec<TextRun>,
    mark: Range<usize>,
    color: gpui::Hsla,
) -> Vec<TextRun> {
    if mark.is_empty() {
        return runs;
    }
    let mut out = Vec::new();
    let mut cursor = 0usize;
    for run in runs {
        let end = cursor + run.len;
        if end <= mark.start || cursor >= mark.end {
            out.push(run);
        } else {
            let a = mark.start.max(cursor);
            let b = mark.end.min(end);
            if a > cursor {
                out.push(TextRun {
                    len: a - cursor,
                    ..run.clone()
                });
            }
            out.push(TextRun {
                len: b - a,
                underline: Some(UnderlineStyle {
                    thickness: px(1.0),
                    color: Some(color),
                    wavy: false,
                }),
                ..run.clone()
            });
            if end > b {
                out.push(TextRun {
                    len: end - b,
                    ..run
                });
            }
        }
        cursor = end;
    }
    out
}

struct EditorLayoutReset {
    layouts: Rc<RefCell<HashMap<usize, (Option<WrappedLine>, Bounds<Pixels>)>>>,
    child: gpui::AnyElement,
}

impl Element for EditorLayoutReset {
    type RequestLayoutState = LayoutId;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, LayoutId) {
        let child_id = self.child.request_layout(window, cx);
        (child_id, child_id)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _: &mut LayoutId,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut LayoutId,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.layouts.borrow_mut().clear();
        self.child.paint(window, cx);
    }
}

impl Render for SourceEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let editor_entity = cx.entity();
        let weak_scroll = cx.weak_entity();
        let bg = self.theme.paper_bg;
        let gutter_color = self.theme.muted;
        let gutter_border = self.theme.line;
        let line_count = self.line_starts.len();
        let digits = line_count.max(1).to_string().len().max(3);
        let gutter_w = px((digits as f32 * 8.5 + 18.0) * self.zoom);
        let is_focused = self.focus_handle.is_focused(window);
        let font_size = px(self.theme.code_size * self.zoom);
        let line_height = editor_line_height(&self.theme, self.zoom);

        let scrollbar = render_vertical_scrollbar(
            "editor-scrollbar",
            &self.list_state,
            &self.theme,
            self.scrollbar_drag.active,
            move |drag, _window, cx| {
                if let Some(view) = weak_scroll.upgrade() {
                    view.update(cx, |ed, cx| {
                        ed.scrollbar_drag = drag;
                        cx.notify();
                    });
                }
            },
        );

        let mut root = div()
            .id("markit-source-editor")
            .relative()
            .size_full()
            .bg(bg)
            .key_context("SourceEditor")
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::on_backspace))
            .on_action(cx.listener(Self::on_delete))
            .on_action(cx.listener(Self::on_enter))
            .on_action(cx.listener(Self::on_tab))
            .on_action(cx.listener(Self::on_left))
            .on_action(cx.listener(Self::on_right))
            .on_action(cx.listener(Self::on_up))
            .on_action(cx.listener(Self::on_down))
            .on_action(cx.listener(Self::on_select_left))
            .on_action(cx.listener(Self::on_select_right))
            .on_action(cx.listener(Self::on_select_up))
            .on_action(cx.listener(Self::on_select_down))
            .on_action(cx.listener(Self::on_home))
            .on_action(cx.listener(Self::on_end))
            .on_action(cx.listener(Self::on_select_home))
            .on_action(cx.listener(Self::on_select_end))
            .on_action(cx.listener(Self::on_page_up))
            .on_action(cx.listener(Self::on_page_down))
            .on_action(cx.listener(Self::on_select_all))
            .on_action(cx.listener(Self::on_copy))
            .on_action(cx.listener(Self::on_cut))
            .on_action(cx.listener(Self::on_paste))
            .on_action(cx.listener(Self::on_undo))
            .on_action(cx.listener(Self::on_redo))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_right_click))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .child(InputHostElement {
                editor: editor_entity.clone(),
            })
            .child(EditorLayoutReset {
                layouts: self.line_layouts.clone(),
                child: list(self.list_state.clone(), move |line_ix, _window, cx| {
                    editor_entity.update(cx, |ed, _cx| {
                        let line_range = ed.line_bounds_bytes(line_ix);
                        let raw = &ed.text[line_range.clone()];
                        let font = ed.theme.mono_font_spec(FontWeight::NORMAL, FontStyle::Normal);
                        let runs = if raw.is_empty() {
                            vec![]
                        } else {
                            ed.syntax_cache
                                .runs_for_line(line_ix, raw, &ed.theme.syntax, &font)
                        };
                        let sel_local = if !ed.selected_range.is_empty()
                            && ed.selected_range.start < line_range.end
                            && ed.selected_range.end > line_range.start
                        {
                            Some(
                                ed.selected_range.start.saturating_sub(line_range.start)
                                    ..ed.selected_range
                                        .end
                                        .min(line_range.end)
                                        .saturating_sub(line_range.start),
                            )
                        } else if !ed.selected_range.is_empty()
                            && ed.selected_range.start <= line_range.start
                            && ed.selected_range.end > line_range.end
                        {
                            Some(0..raw.len())
                        } else {
                            None
                        };
                        let cursor_byte = ed.cursor_offset();
                        let cursor_local = if ed.selected_range.is_empty()
                            && cursor_byte >= line_range.start
                            && cursor_byte <= line_range.end
                        {
                            Some(cursor_byte - line_range.start)
                        } else {
                            None
                        };
                        let marked_local = ed.marked_range.as_ref().and_then(|m| {
                            if m.start < line_range.end && m.end > line_range.start {
                                Some(
                                    m.start.saturating_sub(line_range.start)
                                        ..m.end.min(line_range.end).saturating_sub(line_range.start),
                                )
                            } else {
                                None
                            }
                        });
                        let sel_bg = ed.theme.selection_bg;
                        let caret_color = ed.theme.accent;
                        let layouts = ed.line_layouts.clone();
                        let text_owned = SharedString::from(raw.to_owned());
                        div()
                            .flex()
                            .flex_row()
                            .w_full()
                            .items_start()
                            .pr(px(16.0))
                            .child(
                                div()
                                    .w(gutter_w)
                                    .flex_shrink_0()
                                    .pr(px(10.0))
                                    .mr(px(10.0))
                                    .border_r_1()
                                    .border_color(gutter_border)
                                    .h(line_height)
                                    .flex()
                                    .items_center()
                                    .justify_end()
                                    .text_size(font_size * 0.88)
                                    .font(ed.theme.mono_font_spec(FontWeight::NORMAL, FontStyle::Normal))
                                    .text_color(gutter_color)
                                    .child(format!("{}", line_ix + 1)),
                            )
                            .child(
                                div().flex_1().min_w_0().child(EditorLineElement {
                                    line_ix,
                                    text: text_owned,
                                    font_size,
                                    line_height,
                                    runs,
                                    selection_local: sel_local,
                                    cursor_local,
                                    marked_local,
                                    selection_bg: sel_bg,
                                    caret_color,
                                    is_focused,
                                    layouts,
                                    cached_wrap: Rc::new(RefCell::new(None)),
                                }),
                            )
                            .into_any_element()
                    })
                })
                .size_full()
                .into_any_element(),
            });

        if let Some(bar) = scrollbar {
            root = root.child(bar);
        }
        root
    }
}

fn editor_line_height(theme: &ResolvedTheme, zoom: f32) -> Pixels {
    px((theme.code_size * 1.5 * zoom).max(16.0))
}

fn compute_line_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0];
    for (idx, b) in text.bytes().enumerate() {
        if b == b'\n' {
            starts.push(idx + 1);
        }
    }
    starts
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    fn ime_composition_and_undo_work_with_chinese_and_emoji(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, cx| {
            let mut ed = SourceEditor::new(ResolvedTheme::default(), 1.0, cx);
            ed.set_document("你好🙂".to_owned(), cx);
            ed
        });
        view.update_in(cx, |ed, window, cx| {
            assert_eq!(ed.offset_to_utf16(ed.text().len()), 4);
            ed.set_selected_text_range(1..3, window, cx);
            assert_eq!(&ed.text()[ed.selected_range.clone()], "好🙂");
            ed.replace_and_mark_text_in_range(Some(1..3), "世界", Some(2..2), window, cx);
            assert_eq!(ed.text(), "你世界");
            assert_eq!(ed.marked_range, Some(3..9));
            ed.replace_text_in_range(None, "中文", window, cx);
            assert_eq!(ed.text(), "你中文");
            assert_eq!(ed.marked_range, None);
            ed.on_undo(&EditorUndo, window, cx);
            assert_eq!(ed.text(), "你世界");
            ed.on_undo(&EditorUndo, window, cx);
            assert_eq!(ed.text(), "你好🙂");
            ed.on_redo(&EditorRedo, window, cx);
            assert_eq!(ed.text(), "你世界");
        });
    }

    #[gpui::test]
    fn line_lookup_and_byte_mapping_stay_exact(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, cx| {
            let mut ed = SourceEditor::new(ResolvedTheme::default(), 1.0, cx);
            ed.set_document("第一行\n第二行\n第三行".to_owned(), cx);
            ed
        });
        view.update(cx, |ed, _| {
            assert_eq!(ed.line_count(), 3);
            assert_eq!(ed.line_for_byte(0), 0);
            assert_eq!(ed.line_for_byte(10), 1);
            assert_eq!(ed.line_for_byte(ed.text().len()), 2);
        });
    }
}
