use crate::theme::ResolvedTheme;
use gpui::{
    AnyElement, App, CursorStyle, Hsla, ListState, MouseButton, MouseDownEvent, Pixels, Window,
    div, point, prelude::*, px,
};

#[derive(Clone, Copy, Debug, Default)]
pub struct ScrollbarDrag {
    pub active: bool,
    pub start_y: Pixels,
    pub start_scroll: f32,
    pub thumb_travel: f32,
    pub max_scroll: f32,
}

impl ScrollbarDrag {
    pub fn update_drag(&self, list_state: &ListState, current_y: Pixels) -> bool {
        if !self.active || self.thumb_travel <= 0.5 || self.max_scroll <= 0.0 {
            return false;
        }
        let dy = f32::from(current_y - self.start_y);
        let delta_scroll = dy * (self.max_scroll / self.thumb_travel);
        let target = (self.start_scroll + delta_scroll).clamp(0.0, self.max_scroll);
        list_state.set_offset_from_scrollbar(point(px(0.0), px(-target)));
        true
    }
}

pub fn render_vertical_scrollbar(
    id: &'static str,
    list_state: &ListState,
    theme: &ResolvedTheme,
    is_dragging: bool,
    on_start_drag: impl Fn(ScrollbarDrag, &mut Window, &mut App) + 'static,
) -> Option<AnyElement> {
    let vp_h = f32::from(list_state.viewport_bounds().size.height);
    let max_scroll = f32::from(list_state.max_offset_for_scrollbar().y);
    if vp_h <= 1.0 || max_scroll <= 1.0 {
        return None;
    }
    let scroll_top = (-f32::from(list_state.scroll_px_offset_for_scrollbar().y)).clamp(0.0, max_scroll);
    let content_h = vp_h + max_scroll;
    let pad = 4.0_f32;
    let track_h = (vp_h - pad * 2.0).max(20.0);
    let thumb_h = (track_h * (vp_h / content_h)).clamp(28.0, track_h);
    let thumb_travel = (track_h - thumb_h).max(0.0);
    let thumb_top = if thumb_travel > 0.0 {
        pad + thumb_travel * (scroll_top / max_scroll)
    } else {
        pad
    };

    let mut thumb_color: Hsla = theme.muted;
    thumb_color.a = if is_dragging { 0.65 } else { 0.36 };
    let mut thumb_hover: Hsla = theme.muted;
    thumb_hover.a = 0.62;

    let ls = list_state.clone();
    let vp_top = list_state.viewport_bounds().top();

    let el = div()
        .id(id)
        .absolute()
        .right(px(1.0))
        .top_0()
        .bottom_0()
        .w(px(12.0))
        .cursor(CursorStyle::PointingHand)
        .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            let local_y = f32::from(ev.position.y - vp_top);
            let inside_thumb = local_y >= thumb_top && local_y <= thumb_top + thumb_h;
            let start_scroll = if inside_thumb || thumb_travel <= 0.5 {
                scroll_top
            } else {
                let desired_top = (local_y - thumb_h * 0.5).clamp(pad, pad + thumb_travel);
                let ratio = (desired_top - pad) / thumb_travel;
                let jumped = (ratio * max_scroll).clamp(0.0, max_scroll);
                ls.set_offset_from_scrollbar(point(px(0.0), px(-jumped)));
                jumped
            };
            ls.scrollbar_drag_started();
            on_start_drag(
                ScrollbarDrag {
                    active: true,
                    start_y: ev.position.y,
                    start_scroll,
                    thumb_travel,
                    max_scroll,
                },
                window,
                cx,
            );
        })
        .child(
            div()
                .absolute()
                .right(px(3.0))
                .top(px(thumb_top))
                .w(px(6.0))
                .h(px(thumb_h))
                .rounded(px(3.0))
                .bg(thumb_color)
                .hover(move |s| s.bg(thumb_hover)),
        )
        .into_any_element();

    Some(el)
}
