//! The conversation: its header, its message timeline and its composer.

use std::cell::Cell;
use std::collections::HashMap;
use std::path::Path;

use aedt_settings::{self as settings, Thinking};
use aedt_store::{self as store, Author, Message, Part, ToolRun};
use aedt_ui::{MESSAGE_LINE, attachment, button, icon, motion, sizes, skill, stream, tokens};
use nsh_base::theme;
use nsh_core::{LineHeight, element::desktop::title_bar, prelude::*};

mod composer;
mod rail;
mod tool;

use crate::pages::{changes, zed};

use composer::composer;
use rail::rail;
use tool::{ROW_INSET, tool_run};

/// One session's conversation. The caller keys it by the session, so
/// switching conversations resets the composer and the scroll position.
pub(crate) fn pane(
    session_id: u32,
    sidebar_shown: impl Fn() -> bool + Copy + 'static,
    show_sidebar: impl Fn() + Copy + 'static,
    files_shown: impl Fn() -> bool + Copy + 'static,
    show_files: impl Fn() + Copy + 'static,
    changes_open: Signal<bool>,
) -> View {
    // What the reader folded open or away: a reply read with its thought open
    // starts in it, and a call shows its output where the store left it open.
    let folds = Folds::of(session_id);
    // The timeline's handle: the rail's ticks scroll it to their message.
    let timeline = element_ref();
    // Where the timeline stands, as it reports it: a wheel over the pane's blank
    // sides moves the list from there.
    let scrolled = signal(None::<f32>);
    // The reader's place: the last user message the list shows.
    let current = signal(store::last_user_index(session_id, 0, usize::MAX));
    // Whether the timeline rests at its end, and follows it as the reply
    // grows: the mark that returns there shows while it does not.
    let following = signal(true);
    let enter = motion().entering(motion::fade());

    view()
        .flex_1()
        .min_w(px(0.0))
        .bg(move || theme().background)
        .bind_motion(&enter)
        .child(header(
            session_id,
            sidebar_shown,
            show_sidebar,
            files_shown,
            show_files,
            changes_open,
        ))
        .child(
            view()
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .flex_row()
                // The conversation, and the changes panel in the half beside it
                // while the reader asks for it.
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .min_h(px(0.0))
                        .flex_col()
                        // The messages and the rail beside them: the rail is centered on
                        // this row, not on the composer under it.
                        .child(
                            column(
                                // The blank sides of the messages' column, each taking the
                                // room the settings leave: a wheel over them scrolls the
                                // timeline, and the column keeps the rest of the width.
                                view()
                                    .w_full()
                                    .min_h(px(0.0))
                                    .flex_row()
                                    .child(blank_side(scrolled, following, &timeline))
                                    .child(
                                        view()
                                            .relative()
                                            .flex_none()
                                            .w(move || Length::from(percentage(column_share())))
                                            .min_h(px(0.0))
                                            .child(timeline_view(
                                                session_id, folds, &timeline, current, scrolled,
                                                following,
                                            ))
                                            .child(back_to_end(following, &timeline)),
                                    )
                                    .child(blank_side(scrolled, following, &timeline)),
                                rail(session_id, timeline, current),
                            )
                            .flex_1()
                            .min_h(px(0.0)),
                        )
                        .child(
                            column(
                                view()
                                    .w(move || Length::from(percentage(column_share())))
                                    .child(composer(session_id)),
                                view().w(px(sizes::RAIL)).flex_none(),
                            )
                            .flex_none(),
                        ),
                )
                .child(when(
                    move || changes_open.get() && store::session_path(session_id).is_some(),
                    move || changes::panel(session_id),
                )),
        )
}

/// The share of the pane's width the conversation's column takes: what the
/// settings' blank leaves of it, less the same blank on the other side.
fn column_share() -> f32 {
    let blank = settings::margin() as f32 / 100.0;

    (1.0 - 2.0 * blank).max(0.2)
}

/// One row of the conversation: its `content` centered in the pane, between a
/// gutter as wide as the rail and `aside` — the rail itself beside the
/// messages, an empty gutter beside the composer. The gutters keep the two
/// rows on one column whatever the pane's width.
fn column(content: impl IntoElement, aside: impl IntoElement) -> View {
    view()
        .w_full()
        .flex_row()
        .child(view().w(px(sizes::RAIL)).flex_none())
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .min_h(px(0.0))
                .flex_row()
                .justify_center()
                .child(content),
        )
        .child(aside)
}

/// What the reader folded open or away in a conversation: a thought of a
/// message, and a tool call.
#[derive(Clone, Copy)]
pub(super) struct Folds {
    /// The thoughts the reader opened, each by its message and its place in it.
    thoughts: Signal<Vec<(u32, usize)>>,
    /// What each call shows, by the call's id: absent until the reader decides.
    calls: Signal<HashMap<SharedString, bool>>,
    /// How tall each thought's preview laid out, by the thought's key: a box
    /// that reached the height it stops at holds more than it keeps in view.
    heights: Signal<HashMap<(u32, usize), f32>>,
}

impl Folds {
    /// The folds of `session`: a reply read with its thought open starts in it,
    /// and a call shows its output where the store left it open.
    fn of(session_id: u32) -> Self {
        Self {
            thoughts: signal(store::open_thoughts(session_id)),
            calls: signal(
                store::open_calls(session_id)
                    .into_iter()
                    .map(|call| (call, true))
                    .collect(),
            ),
            heights: signal(HashMap::new()),
        }
    }

    /// Whether the thought at `key` shows.
    fn thought_open(self, key: (u32, usize)) -> bool {
        self.thoughts.with(|thoughts| thoughts.contains(&key))
    }

    /// How tall the preview of the thought at `key` laid out, once it did.
    fn thought_height(self, key: (u32, usize)) -> Option<f32> {
        self.heights.with(|heights| heights.get(&key).copied())
    }

    /// Records the height the preview of the thought at `key` took, when it
    /// changed: every layout pass reports the same height.
    fn set_thought_height(self, key: (u32, usize), height: f32) {
        let held = self.thought_height(key);
        if held.is_some_and(|held| (held - height).abs() <= 0.5) {
            return;
        }

        self.heights.update(|heights| {
            heights.insert(key, height);
        });
    }

    /// Opens or folds away the thought at `key`.
    fn toggle_thought(self, key: (u32, usize)) {
        self.thoughts.update(
            |thoughts| match thoughts.iter().position(|shown| *shown == key) {
                Some(at) => {
                    thoughts.remove(at);
                }
                None => thoughts.push(key),
            },
        );
    }

    /// Whether `tool` shows what it returned: the reader's decision, or, before
    /// they made one, whether it changed files.
    pub(super) fn call_open(self, tool: &ToolRun) -> bool {
        self.calls
            .with(|calls| calls.get(&tool.id).copied())
            .unwrap_or(!tool.changes.is_empty())
    }

    /// Shows or folds away the call `id`, as the reader decided.
    pub(super) fn set_call(self, id: SharedString, open: bool) {
        self.calls.update(|calls| {
            calls.insert(id, open);
        });
    }
}

fn header(
    session_id: u32,
    sidebar_shown: impl Fn() -> bool + Copy + 'static,
    show_sidebar: impl Fn() + Copy + 'static,
    files_shown: impl Fn() -> bool + Copy + 'static,
    show_files: impl Fn() + Copy + 'static,
    changes_open: Signal<bool>,
) -> impl IntoElement {
    view()
        .h(px(sizes::TOPBAR))
        .flex_row()
        .items_center()
        .pr(move || Length::from(title_bar().right + px(12.0)))
        .window_drag(true)
        .border_b_1()
        .border_b_color(move || theme().border)
        // While the sidebar is away, the pane takes its place: the toggle that
        // brings it back is right-aligned where the sidebar's own stands, so it
        // does not move as either appears.
        .child(when(
            move || !sidebar_shown(),
            move || {
                view()
                    .w(px(sizes::SIDEBAR))
                    .flex_none()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .pr_3()
                    .child(
                        button::ghost_icon(icon::panel_left(14.0), "Show the sidebar")
                            .on_press(show_sidebar),
                    )
            },
        ))
        .child(
            text(move || {
                store::session_summary(session_id)
                    .map(|session| session.title)
                    .unwrap_or_else(|| store::UNTITLED.into())
            })
            .flex_1()
            .min_w(px(0.0))
            .pl(px(24.0))
            .text_sm()
            .number_of_lines(1)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(move || theme().foreground),
        )
        // The changes panel's toggle stands at the window's right end, just
        // before the mark that opens the workspace in Zed, then the toggle that
        // shows the files: one row, so each pair keeps the same gap.
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_1()
                .child(changes::toggle(
                    move || store::session_path(session_id),
                    changes_open,
                ))
                // The workspace opens in Zed at the window's right end, beside
                // the toggle that shows the files; while the files show, the
                // panel's own top row carries both marks.
                .child(when(
                    move || !files_shown(),
                    move || {
                        view()
                            .flex_row()
                            .items_center()
                            .gap_1()
                            .child(zed::button(move || store::session_path(session_id)))
                            .child(
                                button::ghost_icon(icon::panel_right(14.0), "Show the files")
                                    .on_press(show_files),
                            )
                    },
                )),
        )
}

fn timeline_view(
    session_id: u32,
    folds: Folds,
    handle: &ElementRef,
    current: Signal<Option<usize>>,
    scrolled: Signal<Option<f32>>,
    following: Signal<bool>,
) -> impl IntoElement {
    // The handle, owned: each row holds it to ask for the end, and the list
    // binds it to scroll.
    let timeline = *handle;

    virtual_list(
        move || store::message_count(session_id),
        move |at| message_row(session_id, folds, at, timeline, following),
    )
    .keys(move || store::message_ids(session_id))
    .element_ref(&timeline)
    // Open at the newest message, then let the list stand where it is as the
    // rows grow: the row that grew asks for the end itself, with an animated
    // scroll, so the reply eases into view a line at a time instead of
    // snapping there.
    .initial_scroll_at_end()
    .scrollbar(false)
    .content_padding_x(px(sizes::CARD_PADDING))
    .content_padding_y(px(24.0))
    .estimated_item_size(px(row_height(session_id)))
    .row_gap(px(16.0))
    // Where it stands, for the wheel that scrolls it from the pane's sides,
    // and whether it follows its end as the content grows.
    .on_scroll(move |event: &ScrollEvent| {
        let before = scrolled.get_untracked();
        let now = event.offset.y.0;
        scrolled.set(Some(now));

        let from_end = event.content_size.height.0 - event.size.height.0 - now;
        // Resting at the end follows it while the content grows; scrolling up
        // away from it stops that, and coming back within a line or two
        // starts it again. The list's own animated scroll keeps it as it eases
        // toward the end, since that one only ever moves down.
        let follow = if from_end <= FOLLOW_SLOP {
            true
        } else if before.is_some_and(|before| now < before) {
            false
        } else {
            following.get_untracked()
        };
        if following.get_untracked() != follow {
            following.set(follow);
        }
    })
    // The reader's place follows what the list shows as it scrolls.
    .on_viewable_items_change(move |items: &ViewableItems| {
        let place = items
            .viewable
            .and_then(|(first, last)| store::last_user_index(session_id, first, last));
        if current.get_untracked() != place {
            current.set(place);
        }
    })
    .flex_1()
}

/// The points one line of a mouse wheel scrolls the timeline, when the wheel is
/// over the pane's blank sides: about one line of a message's prose.
const WHEEL_LINE: f32 = sizes::TEXT_COMPACT * MESSAGE_LINE;

/// How far the timeline may stand from its end and still follow it as the last
/// message grows: a line or two of prose, so the mark hides as the last row
/// settles into view, and a line that lands while the one before it is still
/// easing there keeps the follow.
const FOLLOW_SLOP: f32 = 2.0 * ROW_PROSE_LINE;

/// The mark's clearance from the right and bottom edges of the messages'
/// column, over the list's own padding.
const END_MARK_INSET: f32 = 12.0;

/// A blank side of the messages' column: a wheel over it scrolls the timeline as
/// one over the timeline itself does, from where the list last said it stands.
/// A wheel up there leaves the end the timeline was following.
fn blank_side(
    scrolled: Signal<Option<f32>>,
    following: Signal<bool>,
    timeline: &ElementRef,
) -> impl IntoElement {
    let timeline = *timeline;

    view()
        .flex_1()
        .min_w(px(0.0))
        .on_wheel(move |event: &WheelEvent| {
            // Nothing to move from until the list has reported where it is: it
            // does so as it lays out, at the end it opens on.
            let Some(at) = scrolled.get_untracked() else {
                return;
            };
            let delta = event.delta.points(px(WHEEL_LINE)).y.0;
            // Recorded before the list reports it, so wheels that come before
            // the report move on from where they left it rather than from
            // where the list still is.
            let next = (at + delta).max(0.0);
            scrolled.set(Some(next));
            // Upward, away from the end the list may be easing toward: the
            // list still reports the same offset it was sent to, so the
            // direction of this wheel is what says the reader left.
            if delta < 0.0 {
                following.set(false);
            }
            timeline.scroll_to_offset(px(next), false);
        })
}

/// The mark that returns the timeline to its end, floating over the messages'
/// column while the reader stands away from the last message.
fn back_to_end(following: Signal<bool>, timeline: &ElementRef) -> impl IntoElement {
    let timeline = *timeline;

    view()
        .absolute()
        .right(px(END_MARK_INSET))
        .bottom(px(END_MARK_INSET))
        .child(when(
            move || !following.get(),
            move || {
                let enter = motion().entering(motion::fade());

                button::floating_icon(icon::chevron_down(16.0), "Scroll to bottom")
                    .on_press(move || {
                        following.set(true);
                        timeline.scroll_to_end(true);
                    })
                    .bind_motion(&enter)
            },
        ))
}

/// How tall a row is guessed at before the list measures it, by what the row
/// holds: a message the reader wrote, a thought's bar or a call's row, a line
/// of a reply's prose, and the head and lines of a changed file.
const ROW_USER: f32 = 76.0;
/// A picture a message carried, as a message of its own: the picture, the line
/// under it, and the air between it and the next.
const ROW_PICTURE: f32 = sizes::PICTURE_H + 24.0;
/// The files a message carried, as a message of their own: the line of chips,
/// the line under them, and the air between them and the next.
const ROW_FILES: f32 = sizes::CHIP + 24.0;
const ROW_PART: f32 = 26.0;
const ROW_PROSE_LINE: f32 = 20.0;
const ROW_DIFF_HEAD: f32 = 30.0;
const ROW_DIFF_LINE: f32 = 17.0;

/// The characters a line of a reply's prose holds, on average.
const PROSE_PER_LINE: usize = 80;

/// A row's height as the list guesses it before measuring it: how tall a
/// message of this conversation tends to be. The list maps a scroll offset to
/// rows by these sizes, so a guess far below the rows makes it bind a whole
/// conversation to show one screen of it, and one far above leaves the screen
/// empty while it catches up. Read once, as the conversation opens: a message
/// that arrives later only moves the average a little.
fn row_height(session_id: u32) -> f32 {
    let messages: Vec<Message> = untracked(|| {
        (0..store::message_count(session_id))
            .filter_map(|at| store::message_at(session_id, at))
            .collect()
    });
    let tall: f32 = messages.iter().map(message_height).sum();

    tall / messages.len().max(1) as f32
}

/// How tall a message's row is before it is measured, by what it holds.
fn message_height(message: &Message) -> f32 {
    if message.author == Author::User {
        let pictures = message
            .files
            .iter()
            .filter(|file| attachment::is_image(Path::new(file.as_str())))
            .count() as f32;
        let names = message.files.len() as f32 - pictures;

        return ROW_USER + pictures * ROW_PICTURE + if names > 0.0 { ROW_FILES } else { 0.0 };
    }

    message.parts.iter().fold(0.0, |tall, part| match part {
        Part::Thought(_) => tall + ROW_PART,
        Part::Text(text) => {
            tall + ROW_PROSE_LINE * (text.chars().count() / PROSE_PER_LINE + 1) as f32
        }
        // The files a call changed show open, so their lines count; a call
        // that changed none shows its row alone.
        Part::Tool(tool) => {
            let lines: usize = tool
                .changes
                .iter()
                .map(|change| change.diff.lines().count())
                .sum();

            tall + ROW_PART
                + ROW_DIFF_HEAD * tool.changes.len() as f32
                + ROW_DIFF_LINE * lines as f32
        }
    })
}

/// The column of question ticks at the pane's right edge: one per user message,
/// all light and short at rest. The lit ones — under the pointer, and the last
/// question the list shows — are dark and long; a press jumps to it.
/// What `message` says, as the preview's text binds it: the words the reader
/// wrote, without the paths its files were sent under.
pub(super) fn said_of(
    message: Memo<Option<Message>>,
) -> impl Fn() -> SharedString + Copy + 'static {
    move || {
        message.with(|message| {
            message
                .as_ref()
                .map(|message| SharedString::from(said(message)))
                .unwrap_or_default()
        })
    }
}

/// A cell, made once and given other messages as it is reused.
fn message_row(
    session_id: u32,
    folds: Folds,
    at: Position,
    timeline: ElementRef,
    following: Signal<bool>,
) -> impl IntoElement {
    let message = computed(move || store::message_at(session_id, at.index()));
    let from_user =
        move || message.with(|message| message.as_ref().is_some_and(|m| m.author == Author::User));
    // How tall this row last laid out. A row that grew while the timeline
    // follows its end — the reply arriving, a thought or a call opened under
    // it, a message just sent — asks for the end again, so the list eases
    // there instead of the content moving under the reader.
    let tall = Cell::new(0.0f32);

    view()
        .w_full()
        .on_layout(move |bounds: &Bounds<Points>| {
            let height = bounds.size.height.0;
            let grew = height > tall.get() + 0.5;
            tall.set(height);

            if grew && following.get_untracked() {
                timeline.scroll_to_end(true);
            }
        })
        .child(
            when(from_user, move || user_message(message))
                .otherwise(move || assistant_message(message, folds)),
        )
}

fn user_message(message: Memo<Option<Message>>) -> impl IntoElement {
    let shown = computed(move || {
        message.with(|message| message.as_ref().map(said_parts).unwrap_or_default())
    });

    view()
        .w_full()
        .gap_1()
        // The pictures the message carried come first, each as a message of its
        // own: what it shows reads before the words that came with it.
        .child(each(
            move || pictures(message),
            |path| path.clone(),
            move |path, _| picture_message(path, message),
        ))
        // The files it carried that are not pictures come next, each as its own
        // name: the path a file was sent under is the model's to read, not the
        // transcript's to show.
        .child(when(
            move || !files(message).is_empty(),
            move || files_message(message),
        ))
        // The words the reader wrote, when there are any: a message that carried
        // files alone shows them, and no empty bubble under them.
        .child(when(
            move || {
                message.with(|message| {
                    message
                        .as_ref()
                        .is_some_and(|message| !said(message).is_empty())
                })
            },
            move || {
                view()
                    .w_full()
                    .gap_1()
                    .child(
                        view().w_full().flex_row().justify_end().child(
                            view()
                                .max_w(px(sizes::MESSAGE_MAX))
                                .rounded(move || theme().radius)
                                .bg(tokens::bubble)
                                .p_2()
                                .child(view().flex_row().flex_wrap().items_start().gap_2().child(
                                    each(
                                        move || shown.get().parts,
                                        |(at, _)| *at,
                                        |part, _| {
                                            let (_, part) = part.get();
                                            match part {
                                                SaidPart::Skill(id) => {
                                                    skill::label(id).into_element()
                                                }
                                                SaidPart::Words(words) => text(words)
                                                    .min_w(px(0.0))
                                                    .py(px(2.0))
                                                    .text_sm()
                                                    .line_height(LineHeight::Multiple(MESSAGE_LINE))
                                                    .selectable(true)
                                                    .text_color(move || theme().primary_foreground)
                                                    .into_element(),
                                            }
                                        },
                                    ),
                                )),
                        ),
                    )
                    .child(
                        view()
                            .w_full()
                            .flex_row()
                            .items_center()
                            .justify_end()
                            .gap_1()
                            .child(message_meta(message))
                            .child(copy_message(message)),
                    )
            },
        ))
}

/// A picture a message carried, as a message of its own: the picture, and under
/// it the same line the message it came with carries.
fn picture_message(
    path: ReadSignal<SharedString>,
    message: Memo<Option<Message>>,
) -> impl IntoElement {
    let picked = path.with_untracked(|path| path.clone());

    view()
        .w_full()
        .gap_1()
        // The room a message keeps from the next one, under the line it carries.
        .pb_3()
        .child(
            view()
                .w_full()
                .flex_row()
                .justify_end()
                .child(attachment::picture(picked)),
        )
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_end()
                .gap_1()
                .child(message_meta(message)),
        )
}

/// The files a message carried, as a message of its own: a chip per file, and
/// under them the same line the message it came with carries.
fn files_message(message: Memo<Option<Message>>) -> impl IntoElement {
    view()
        .w_full()
        .gap_1()
        // The room a message keeps from the next one, under the line it carries.
        .pb_3()
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .justify_end()
                .gap_2()
                .child(each(
                    move || files(message),
                    |path| path.clone(),
                    move |path, _| file_chip(path),
                )),
        )
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_end()
                .gap_1()
                .child(message_meta(message)),
        )
}

/// One file a message carried, called by its name: the whole path it came from
/// is what a screen reader hears.
fn file_chip(path: ReadSignal<SharedString>) -> impl IntoElement {
    let picked = path.with_untracked(|path| path.clone());
    let name = attachment::file_name(Path::new(picked.as_str()));

    attachment::file(name).optional_label(Some(picked))
}

/// The files a message carried that are not pictures, in the order they were
/// picked: the transcript names each one, without the path it was sent under.
fn files(message: Memo<Option<Message>>) -> Vec<SharedString> {
    message.with(|message| {
        message.as_ref().map_or_else(Vec::new, |message| {
            message
                .files
                .iter()
                .filter(|file| !attachment::is_image(Path::new(file.as_str())))
                .cloned()
                .collect()
        })
    })
}

/// The pictures a message carried, in the order they were picked.
fn pictures(message: Memo<Option<Message>>) -> Vec<SharedString> {
    message.with(|message| {
        message.as_ref().map_or_else(Vec::new, |message| {
            message
                .files
                .iter()
                .filter(|file| attachment::is_image(Path::new(file.as_str())))
                .cloned()
                .collect()
        })
    })
}

/// What a user message shows, piece by piece: the words, and each skill's chip
/// where the reader put it. Each piece keeps where it stands, its key in the
/// list that draws it.
#[derive(Clone, Debug, Default, PartialEq)]
struct Said {
    parts: Vec<(usize, SaidPart)>,
}

/// One piece of what a user message shows.
#[derive(Clone, Debug, PartialEq)]
enum SaidPart {
    Words(SharedString),
    Skill(SharedString),
}

/// What the reader wrote, in the pieces the transcript draws: each `/skill:<id>`
/// command becomes a chip in its place among the words.
fn said_parts(message: &Message) -> Said {
    let body = said(message);
    let mut parts = Vec::new();
    for part in aedt_bridge::say_parts(&body) {
        let part = match part {
            aedt_bridge::SayPart::Words(words) => {
                let words = words.trim();
                if words.is_empty() {
                    continue;
                }
                SaidPart::Words(SharedString::from(words.to_owned()))
            }
            aedt_bridge::SayPart::Skill(id) => SaidPart::Skill(SharedString::from(id)),
        };
        parts.push((parts.len(), part));
    }

    Said { parts }
}

/// What the reader wrote, as the transcript shows it: the message's text without
/// the paths of the files it shows as messages of their own. The paths stay in
/// the text the model reads, where they say where each file came from.
fn said(message: &Message) -> String {
    let body = message.body();
    if message.files.is_empty() {
        return body;
    }

    let carried: Vec<&str> = message.files.iter().map(SharedString::as_str).collect();
    let mut kept: Vec<&str> = body
        .lines()
        .filter(|line| !carried.contains(line))
        .collect();
    while kept.last().is_some_and(|line| line.trim().is_empty()) {
        kept.pop();
    }

    kept.join("\n")
}

/// A message's trailing action: puts the words it shows on the clipboard.
fn copy_message(message: Memo<Option<Message>>) -> impl IntoElement {
    let copy = move || {
        let said = message.with(|message| message.as_ref().map(said).unwrap_or_default());
        if said.is_empty() {
            return;
        }
        let write = set_clipboard(said);
        spawn(async move {
            if write.await == ClipboardWrite::Failed {
                eprintln!("copy message: the clipboard refused the write");
            }
        });
    };

    button::ghost_icon(icon::copy(14.0), "Copy message")
        .text_color(move || tokens::caption().opacity(0.8))
        .on_press(copy)
}

/// The muted line under a message: when it was sent, and for a reply the model
/// it ran on and how long it took. The caller aligns it; it reads the message
/// where that message now is.
fn message_meta(message: Memo<Option<Message>>) -> impl IntoElement {
    when(
        move || {
            message.with(|message| {
                message
                    .as_ref()
                    .is_some_and(|message| message.meta.is_some())
            })
        },
        move || {
            text(move || {
                message.with(|message| {
                    message
                        .as_ref()
                        .and_then(|message| message.meta.as_ref())
                        .map(|meta| meta.time.clone())
                        .unwrap_or_default()
                })
            })
            .text_xs()
            .text_color(move || tokens::caption().opacity(0.8))
        },
    )
}

/// What a reply adds to that line: the model it ran on and how long it took.
fn message_detail(message: Memo<Option<Message>>) -> impl IntoElement {
    text(move || {
        message.with(|message| {
            message
                .as_ref()
                .and_then(|message| message.meta.as_ref())
                .and_then(|meta| meta.detail.clone())
                .map(|detail| format!("· {detail}"))
                .unwrap_or_default()
        })
    })
    .text_xs()
    .text_color(move || tokens::caption().opacity(0.8))
}

fn assistant_message(message: Memo<Option<Message>>, folds: Folds) -> impl IntoElement {
    view()
        .w_full()
        .gap_1()
        // The reply in the order it happened: what it thought, the call it
        // made, what it answered, and so on, each where it came.
        .child(each(
            // The reply's parts by their place and what each is: a row reads
            // the part it shows from the message, so the list does not copy
            // every part of every reply each time it is built.
            move || {
                message.with(|message| {
                    message.as_ref().map_or_else(Vec::new, |message| {
                        message
                            .parts
                            .iter()
                            .enumerate()
                            .map(|(at, part)| (at, PartKind::of(part)))
                            .collect()
                    })
                })
            },
            |part| *part,
            move |part, _| {
                let (at, kind) = part.with_untracked(|part| *part);
                part_of(message, at, kind, folds)
            },
        ))
        .child(when(
            // A reply still arriving keeps no line under it: the time, the
            // model, the duration and the copy at its end belong to a reply
            // that ended.
            move || {
                message.with(|message| message.as_ref().is_some_and(|message| !message.streaming))
            },
            move || {
                // The model and the duration show while the pointer is over the
                // row they share; when the reply was sent always shows.
                view()
                    .group()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .child(copy_message(message))
                    .child(message_meta(message))
                    .child(
                        view()
                            .opacity(0.0)
                            .group_hover(|s| s.opacity(1.0))
                            .group_focus_within(|s| s.opacity(1.0))
                            .transition_opacity()
                            .duration(motion::row_duration())
                            .ease_out()
                            .child(message_detail(message)),
                    )
            },
        ))
}

/// What a part of a reply is, which decides how its row is drawn.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum PartKind {
    Thought,
    Text,
    Tool,
}

impl PartKind {
    fn of(part: &Part) -> Self {
        match part {
            Part::Thought(_) => Self::Thought,
            Part::Text(_) => Self::Text,
            Part::Tool(_) => Self::Tool,
        }
    }
}

/// One stretch of the reply, drawn by what it is: a thought, a call, or a
/// stretch of what it answered. The kind is the row's identity along with its
/// place, and not read here: the list gives a cell another message as it
/// scrolls, and a row keyed only by its place would keep the kind of the
/// message before it.
fn part_of(
    message: Memo<Option<Message>>,
    at: usize,
    kind: PartKind,
    folds: Folds,
) -> impl IntoElement {
    match kind {
        PartKind::Thought => thought(message, at, folds).into_element(),
        PartKind::Text => text_part(message, at).into_element(),
        PartKind::Tool => {
            // The call this part holds, which is the one the card reads as it
            // runs and once its result is in.
            let tool = computed(move || {
                message.with(|message| {
                    message
                        .as_ref()
                        .and_then(|message| match message.parts.get(at) {
                            Some(Part::Tool(tool)) => Some(tool.clone()),
                            _ => None,
                        })
                        .unwrap_or_default()
                })
            });

            tool_run(tool, folds).into_element()
        }
    }
}

/// A stretch of the reply's answer, read as Markdown. One renderer draws it
/// from its first word to its last, so the lines that settle are the lines the
/// reader watched arrive.
fn text_part(message: Memo<Option<Message>>, at: usize) -> impl IntoElement {
    stream::markdown(
        move || body_of(message, at),
        move || text_streaming(message, at),
    )
}

/// Whether the reply's stretch `at` is still arriving: it is the last part of a
/// message still being written.
fn text_streaming(message: Memo<Option<Message>>, at: usize) -> bool {
    message.with(|message| {
        message
            .as_ref()
            .is_some_and(|message| message.streaming && message.parts.len() == at + 1)
    })
}

/// What the reply's stretch `at` says, as it stands.
fn body_of(message: Memo<Option<Message>>, at: usize) -> SharedString {
    message.with(|message| {
        message
            .as_ref()
            .and_then(|message| match message.parts.get(at) {
                Some(Part::Text(text)) => Some(text.clone()),
                _ => None,
            })
            .unwrap_or_default()
    })
}

/// What the thought at `at` says, trimmed, while that part is a thought.
fn thought_text(message: Memo<Option<Message>>, at: usize) -> Option<String> {
    message.with(|message| {
        message
            .as_ref()
            .and_then(|message| match message.parts.get(at) {
                Some(Part::Thought(text)) => Some(text.trim_end().to_owned()),
                _ => None,
            })
    })
}

/// Whether the thought at `at` has arrived.
fn has_thought(message: Memo<Option<Message>>, at: usize) -> bool {
    thought_text(message, at).is_some_and(|text| !text.is_empty())
}

/// Whether the thought at `at` is the one arriving: it is the last part of a
/// reply still being written.
fn writing(message: Memo<Option<Message>>, at: usize) -> bool {
    message.with(|message| {
        message
            .as_ref()
            .is_some_and(|message| message.streaming && message.parts.len() == at + 1)
    })
}

/// One thought of the reply: its text under the quiet bar that folds it away,
/// shown as the reader's settings ask — folded, open, open while it arrives,
/// or its last lines. A part nothing reasoned in shows nothing.
fn thought(message: Memo<Option<Message>>, at: usize, folds: Folds) -> impl IntoElement {
    let key = move || message.with(|message| message.as_ref().map(|message| (message.id, at)));
    let opened = move || key().is_some_and(|key| folds.thought_open(key));
    let shown = move || {
        match settings::thinking() {
            // Folded away, even while it arrives.
            Thinking::Collapsed => opened(),
            // Always open: the reader's fold is not what decides here.
            Thinking::Expanded | Thinking::Preview => true,
            // Open while it arrives, and after while the reader leaves it open.
            Thinking::Auto => opened() || writing(message, at),
        }
    };
    // Whether the preview cuts the thought: its box stops growing at the lines
    // it keeps in view, so a box that reached that height hides more above it.
    let clipped = move || {
        key().is_some_and(|key| {
            folds
                .thought_height(key)
                .is_some_and(|height| height + 0.5 >= PREVIEW_LINES * THINKING_LINE)
        })
    };
    // Whether the thought's row opens it: a mode that always shows the whole
    // thought leaves nothing to open, and the preview has nothing to open while
    // it keeps all of the thought in view.
    let foldable = move || match settings::thinking() {
        Thinking::Expanded => false,
        Thinking::Preview => opened() || clipped(),
        Thinking::Collapsed | Thinking::Auto => true,
    };
    // Whether the whole thought shows, as the row's chevron tells it: in the
    // preview the reader's fold decides, elsewhere the thought shows all of
    // itself or not at all.
    let whole = move || match settings::thinking() {
        Thinking::Preview => opened() || !clipped(),
        _ => shown(),
    };

    when(
        move || has_thought(message, at),
        move || {
            view()
                .w_full()
                .gap_1()
                .child(thinking_bar(key, folds, foldable, whole))
                .child(when(shown, move || {
                    // The line that walks beside a thought, as long as the thought
                    // shows and no longer: it hangs from the bulb that opened it.
                    // The blank line an answer opens below the thought is a margin
                    // here, outside the line, so the line ends where the text does.
                    view()
                        .relative()
                        .w_full()
                        .mb(move || Length::from(px(thought_bottom(message, at))))
                        .child(
                            view()
                                .absolute()
                                .left(px(THINKING_RULE))
                                .top(px(0.0))
                                .bottom(px(0.0))
                                .w(px(1.0))
                                .bg(move || theme().border),
                        )
                        .child(thinking_body(message, at, folds, key))
                }))
        },
    )
}

/// The quiet row over a thought: its bulb and its name — the row the reader
/// presses to open the thought or fold it back — and the chevron that shows
/// which of the two a press does while the pointer is over the row.
fn thinking_bar(
    key: impl Fn() -> Option<(u32, usize)> + Copy + 'static,
    folds: Folds,
    foldable: impl Fn() -> bool + Copy + 'static,
    whole: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    let toggle = move || {
        let Some(key) = key() else {
            return;
        };
        folds.toggle_thought(key);
    };
    // Everything the row holds: the bulb and its name in one ink, the one a
    // call's mark and name take, and the chevron at its end.
    let row = move || {
        view()
            .w_full()
            .flex_row()
            .items_center()
            .justify_between()
            .gap_2()
            .px_1()
            .py(px(2.0))
            .rounded(move || theme().radius)
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .text_color(|| tokens::meta().opacity(0.8))
                    .child(icon::bulb(14.0))
                    .child(text("Thinking").text_xs()),
            )
            .child(when(foldable, move || {
                view()
                    .opacity(0.0)
                    .group_hover(|s| s.opacity(1.0))
                    .group_focus_within(|s| s.opacity(1.0))
                    .transition_opacity()
                    .duration(motion::row_duration())
                    .ease_out()
                    .child(
                        when(whole, || icon::chevron_up(14.0))
                            .otherwise(|| icon::chevron_down(14.0)),
                    )
            }))
    };

    view().w_full().group().text_color(tokens::meta).child(
        // While there is something to open, the whole row is the control:
        // the pointer's wash covers the row, and the chevron only says
        // what a press will do.
        when(foldable, move || {
            button::bare()
                .w_full()
                .cursor_pointer()
                .accessibility_label("Expand or collapse the thinking")
                .hover(|s| s.bg(move || theme().muted))
                .transition_colors()
                .duration(motion::row_duration())
                .ease_out()
                .on_press(toggle)
                .child(row())
        })
        .otherwise(row),
    )
}

/// What a thought shows: its last lines in the preview mode, all of it
/// otherwise, and all of it in the preview while the reader opened it.
fn thinking_body(
    message: Memo<Option<Message>>,
    at: usize,
    folds: Folds,
    key: impl Fn() -> Option<(u32, usize)> + Copy + 'static,
) -> impl IntoElement {
    when(
        move || {
            settings::thinking() == Thinking::Preview
                && !key().is_some_and(|key| folds.thought_open(key))
        },
        move || thinking_preview(message, at, folds, key).into_element(),
    )
    .otherwise(move || thinking_text(message, at).into_element())
}

/// Where a thought's text starts: under the word beside its bulb, past the
/// row's inset, the mark and the gap between them.
const THINKING_TEXT_INSET: f32 = 26.0;

/// Where the line beside a thought stands: under the middle of its bulb, which
/// the bar insets by 4 points and draws 14 wide.
const THINKING_RULE: f32 = 11.0;

/// The thought's own text size, and the blank line kept under it while the
/// answer follows: one line of that text, so the answer opens a line below the
/// thought.
const THINKING_LINE: f32 = sizes::TEXT_COMPACT * MESSAGE_LINE;

/// The lines of a thought the preview keeps in view.
const PREVIEW_LINES: f32 = 6.0;

/// What a thought ends with: the blank line, one line of its own text, while
/// the answer follows it, so the answer opens a line below — and a call's own
/// inset while a call does, so a call after a thought sits where two calls sit
/// with one another. A thought that nothing follows yet keeps the blank line,
/// which is the room the answer will take.
fn thought_bottom(message: Memo<Option<Message>>, at: usize) -> f32 {
    let answered = message.with(|message| {
        message
            .as_ref()
            .is_none_or(|message| matches!(message.parts.get(at + 1), None | Some(Part::Text(_))))
    });

    if answered { THINKING_LINE } else { ROW_INSET }
}

/// The thought's own text, quieter than the answer it led to: the ink a call's
/// arguments take. The same renderer draws it while it arrives and after, so
/// its lines do not change when the thought is done.
fn thinking_text(message: Memo<Option<Message>>, at: usize) -> impl IntoElement {
    stream::plain(
        move || thought_body(message, at),
        move || writing(message, at),
    )
    .w_full()
    .pl(px(THINKING_TEXT_INSET))
}

/// What the thought at `at` says, as it stands.
fn thought_body(message: Memo<Option<Message>>, at: usize) -> SharedString {
    SharedString::from(thought_text(message, at).unwrap_or_default())
}

/// The thought's last lines, up to [`PREVIEW_LINES`] of them: the box grows
/// with the text until it holds that many, and from then on the end of what
/// arrived stays at its bottom while what came before is pushed up out of it.
fn thinking_preview(
    message: Memo<Option<Message>>,
    at: usize,
    folds: Folds,
    key: impl Fn() -> Option<(u32, usize)> + Copy + 'static,
) -> impl IntoElement {
    view().w_full().pl(px(THINKING_TEXT_INSET)).child(
        view()
            .w_full()
            .max_h(px(PREVIEW_LINES * THINKING_LINE))
            .flex_col()
            // The text keeps its own height past the box's, so its end sits
            // at the box's bottom and its start is what the box clips.
            .justify_end()
            .overflow_hidden()
            // A box that reached the height it stops at holds more than it
            // shows, which is what lets the row above it open the thought.
            .on_layout(move |bounds: &Bounds<Points>| {
                if let Some(key) = key() {
                    folds.set_thought_height(key, bounds.size.height.0);
                }
            })
            .child(
                stream::plain(
                    move || thought_body(message, at),
                    move || writing(message, at),
                )
                .w_full()
                .flex_none(),
            ),
    )
}
