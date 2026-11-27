//! A skill the reader chose: the mark and name the composer holds among the
//! words, and the transcript shows before them.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::{icon, sizes};

/// A skill's chip: its mark and its id, as it stands among the words the
/// composer sends, and at the head of the message the transcript shows. The
/// words around it are the editor's, so the chip takes no press of its own.
pub fn label(name: SharedString) -> impl IntoElement {
    view()
        .flex_none()
        .flex_row()
        .items_center()
        .gap_1()
        .px_1()
        .py(px(2.0))
        .max_w(px(sizes::CHIP_MAX_W))
        .rounded(move || theme().radius)
        .border_1()
        .border_color(move || theme().border.opacity(0.6))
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
