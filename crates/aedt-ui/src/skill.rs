//! A skill the reader chose: the mark and name the composer and the transcript
//! show, before the words the skill runs on.

use nsh_base::{ButtonElement, button, theme};
use nsh_core::{element::StyleRefinement, prelude::*};

use crate::{icon, motion, sizes, state};

/// The skill chip in the composer: the mark, the id, and a cross that takes it
/// out of the next message.
pub fn chip(name: SharedString, remove: impl Fn() + 'static) -> ButtonElement {
    let label = format!("Remove skill {name}");
    let reduce = reduce_motion();
    let press = move |s: StyleRefinement| {
        let s = s.bg(move || theme().accent);
        if reduce { s } else { s.scale(0.97) }
    };

    button()
        .accessibility_label(label)
        .h(px(sizes::CHIP))
        .max_w(px(sizes::CHIP_MAX_W))
        .flex_row()
        .items_center()
        .gap_1()
        .pl_1()
        .pr_0p5()
        .rounded(move || theme().radius)
        .border_1()
        .border_color(move || theme().border)
        .hover(|s| s.bg(move || theme().muted))
        .active(press)
        .focus_visible(state::focus_ring)
        .hit_slop(EdgeInsets::all(px(2.0)))
        .transition_colors()
        .duration(motion::row_duration())
        .ease_out()
        .on_press(remove)
        .child(
            view()
                .flex_none()
                .text_color(move || theme().muted_foreground)
                .child(icon::sparkle(14.0)),
        )
        .child(
            text(name)
                .min_w(px(0.0))
                .truncate()
                .text_sm()
                .text_color(move || theme().foreground),
        )
        .child(
            view()
                .flex_none()
                .text_color(move || theme().muted_foreground)
                .child(icon::x(12.0)),
        )
}

/// The same skill after it was sent: no cross, because there is nothing left to
/// take out of the message.
pub fn label(name: SharedString) -> impl IntoElement {
    view()
        .flex_none()
        .flex_row()
        .items_center()
        .gap_1()
        .px_1()
        .py(px(2.0))
        .rounded(move || theme().radius)
        .border_1()
        .border_color(move || theme().border)
        .child(
            view()
                .flex_none()
                .text_color(move || theme().muted_foreground)
                .child(icon::sparkle(14.0)),
        )
        .child(
            text(name)
                .min_w(px(0.0))
                .truncate()
                .text_sm()
                .text_color(move || theme().foreground),
        )
}
