//! The composer: the card the reader writes in, and the model and effort the
//! next reply asks.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use aedt_bridge::{McpState, McpStatus};
use aedt_provider::Effort;
use aedt_settings as settings;
use aedt_store as store;
use aedt_ui::{attachment, button, icon, input, menu, sizes, skill, surface, tokens};
use nsh_base::{SubmenuEvent, theme};
use nsh_core::{file_dialog::OpenDialog, keymap::When, prelude::*};

mod skills;

pub(super) fn composer(session_id: u32, draft: Signal<String>) -> impl IntoElement {
    // The files the next message carries, in the order they were picked.
    let files = signal(Vec::<PathBuf>::new());
    // The skill the next message runs, chosen from the composer's slash menu.
    let skill = signal(Option::<skills::Skill>::None);
    let can_send = move || {
        !draft.with(|draft| draft.trim().is_empty())
            || files.with(|files| !files.is_empty())
            || skill.with(Option::is_some)
    };
    let submit = move || {
        let text = draft.get_untracked();
        let attached = files.get_untracked();
        let selected = skill.get_untracked();
        if text.trim().is_empty() && attached.is_empty() && selected.is_none() {
            return;
        }
        let text = match selected {
            Some(skill) if text.trim().is_empty() => format!("/skill:{}", skill.id),
            Some(skill) => format!("/skill:{} {text}", skill.id),
            None => text,
        };
        aedt_bridge::ask(session_id, &text, &attached);
        draft.set(String::new());
        files.set(Vec::new());
        skill.set(None);
    };
    // Why a voice attempt failed; the status bar under the card shows it until
    // it has been read.
    let notice = signal(Option::<SharedString>::None);
    // What the microphone wrote down goes into the draft, on a line of its own
    // when the draft already has words.
    effect(move || {
        let voice = aedt_bridge::voice::state().get();

        if let Some(heard) = voice.heard.clone() {
            draft.update(|draft| speak(draft, heard.as_str()));
            aedt_bridge::voice::take();
        }
        if voice.error != notice.get_untracked() {
            let error = voice.error.clone();
            notice.set(error.clone());
            if error.is_some() {
                set_timeout(Duration::from_secs(6), aedt_bridge::voice::take);
            }
        }
    });
    // Opening a conversation puts the reader in the composer: the field takes
    // the keys once it is on screen.
    let field = element_ref();
    set_timeout(Duration::from_millis(50), move || field.focus());
    // How many times the field has been made. A field made after the file
    // panel is gone comes back in its own box, and takes the keys there: the
    // one the pick left behind can sit out of it, drawn at the top of the
    // pane's content where a press no longer reaches it.
    let made = signal(0u32);

    view()
        .pb_2()
        .gap_2()
        .child(composer_card(
            session_id,
            draft,
            files,
            skill,
            can_send,
            submit,
            ComposerHandle { field, made },
        ))
        .child(status_line(session_id, notice))
}

/// How often the status line asks the session's agent what its MCP servers do.
const MCP_POLL: Duration = Duration::from_millis(500);

/// The dot that says whether an MCP server runs.
const MCP_DOT: f32 = 6.0;

/// The room the dot keeps on its top, bottom and left: a row as tall as a
/// session's, with the dot centered.
const MCP_INSET: f32 = (sizes::LIST_ROW - MCP_DOT) / 2.0;

/// The room between the dot and the name, and the name's widest line.
const MCP_GAP: f32 = 8.0;
const MCP_TEXT_MAX: f32 = sizes::MCP_POPOVER_W - 2.0 * MCP_INSET - MCP_DOT - MCP_GAP;

/// The line under the card: what the session's MCP servers are doing, and a
/// voice attempt that failed.
fn status_line(session_id: u32, notice: Signal<Option<SharedString>>) -> impl IntoElement {
    let servers = signal(Vec::<McpStatus>::new());
    effect(move || {
        spawn(async move {
            loop {
                let next = aedt_bridge::mcp_status(session_id);
                if servers.get_untracked() != next {
                    servers.set(next);
                }
                timer(MCP_POLL).await;
            }
        });
    });

    view()
        .h(px(sizes::STATUS))
        .px(px(sizes::CARD_PADDING))
        .flex_row()
        .items_center()
        .child(when(
            move || !servers.get().is_empty(),
            move || mcp_line(servers),
        ))
        .child(when(
            move || notice.get().is_some(),
            move || {
                view().flex_1().min_w(px(0.0)).child(
                    text(move || notice.get_untracked().unwrap_or_default())
                        .truncate()
                        .text_xs()
                        .text_color(move || theme().destructive),
                )
            },
        ))
}

/// How many of the session's MCP servers run, and, under the pointer, each
/// server's name with the dot that says how it stands.
fn mcp_line(servers: Signal<Vec<McpStatus>>) -> impl IntoElement {
    let hovered = signal(false);

    view()
        .relative()
        .h_full()
        .flex_row()
        .items_center()
        .pr_3()
        .text_color(tokens::caption)
        .on_mouse_enter(move |_: &MouseEvent| hovered.set(true))
        .on_mouse_leave(move |_: &MouseEvent| hovered.set(false))
        .child(icon::plug(12.0))
        .child(when(move || hovered.get(), move || mcp_servers(servers)))
}

/// The card the MCP row opens on hover: one line for each server.
fn mcp_servers(servers: Signal<Vec<McpStatus>>) -> impl IntoElement {
    surface::card(surface::Surface::Preview)
        .absolute()
        .left(px(0.0))
        .bottom(px(sizes::STATUS + 4.0))
        .max_w(px(sizes::MCP_POPOVER_W))
        .pointer_events(PointerEvents::None)
        .child(each(
            move || servers.get(),
            |server| server.name.clone(),
            |server, _| server_row(server),
        ))
}

/// One server in the MCP card: its state's dot, then its name.
fn server_row(server: ReadSignal<McpStatus>) -> impl IntoElement {
    view()
        .h(px(sizes::LIST_ROW))
        .px(px(MCP_INSET))
        .flex_row()
        .items_center()
        .gap(px(MCP_GAP))
        .child(
            view()
                .w(px(MCP_DOT))
                .h(px(MCP_DOT))
                .rounded_full()
                .bg(move || match server.get().state {
                    McpState::Running => tokens::success(),
                    McpState::Idle => theme().muted_foreground,
                    McpState::Error => theme().destructive,
                }),
        )
        .child(
            text(move || SharedString::from(server.get().name.clone()))
                .max_w(px(MCP_TEXT_MAX))
                .truncate()
                .text_size(px(sizes::TEXT_COMPACT))
                .text_color(move || theme().foreground),
        )
}

/// `words` added to `draft`, after a space while the draft already has some.
fn speak(draft: &mut String, words: &str) {
    if !draft.is_empty() && !draft.ends_with(char::is_whitespace) {
        draft.push(' ');
    }
    draft.push_str(words);
}

/// The floating composer: a rounded card whose input sits on top and whose
/// round send button sits in the toolbar row below. The card is the frame:
/// the input itself is borderless, and the card's own edge is a whisper with a
/// shadow under it, not a ring that lights up.
/// The field's handle and the generation that keeps it in the card, kept
/// together as `composer_card` passes them on.
#[derive(Clone, Copy)]
struct ComposerHandle {
    field: ElementRef,
    made: Signal<u32>,
}

fn composer_card(
    session_id: u32,
    draft: Signal<String>,
    files: Signal<Vec<PathBuf>>,
    skill: Signal<Option<skills::Skill>>,
    can_send: impl Fn() -> bool + Copy + 'static,
    submit: impl Fn() + Copy + 'static,
    handle: ComposerHandle,
) -> impl IntoElement {
    let ComposerHandle { field, made } = handle;
    // Where the caret is, in UTF-16 units, as the field reports it: the slash
    // menu narrows to the token the caret is in, not to the end of the draft.
    let caret = signal(0u32);
    let slash = computed(move || Slash::at(&draft.get(), caret.get()));
    let slash_open = signal(false);
    effect(move || {
        let show = slash.with(Option::is_some);
        if show != slash_open.get_untracked() {
            slash_open.set(show);
        }
    });
    let skills = skills::load(store::session_path(session_id).as_deref().map(Path::new));

    surface::card(surface::Surface::Composer)
        .p(px(sizes::CARD_PADDING))
        .child(slash_menu(
            draft, caret, slash, slash_open, skills, skill, field,
        ))
        .child(
            view()
                .relative()
                .gap_2()
                // What the next message carries, above the words it sends.
                .child(when(
                    move || files.with(|files| !files.is_empty()),
                    move || {
                        view()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(each(
                                move || files.get(),
                                |path| path.clone(),
                                move |path, _| attachment_chip(path, files),
                            ))
                    },
                ))
                .child(
                    view()
                        .flex_row()
                        .items_start()
                        .gap_2()
                        .child(when(
                            move || skill.with(Option::is_some),
                            move || {
                                let name = skill.with(|skill| {
                                    skill
                                        .as_ref()
                                        .map(|skill| SharedString::from(skill.id.clone()))
                                        .unwrap_or_default()
                                });
                                skill::chip(name, move || {
                                    skill.set(None);
                                    field.focus();
                                })
                            },
                        ))
                        .child(view().flex_1().min_w(px(0.0)).child(dynamic(move || {
                            let made = made.get();
                            untracked(|| {
                                input::composer(draft, submit, move |selection| {
                                    caret.set(selection.start);
                                })
                                .label("Message")
                                .auto_focus(true)
                                .element_ref(&field)
                                .key(format!("composer-{made}"))
                            })
                        }))),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        // The files a message carries start at the row's left
                        // end: the send stays alone at its right.
                        .child(attach_button(files, field, made))
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(model_picker())
                                // The microphone: only a provider that writes
                                // speech down can give the button anything to do.
                                .child(when(move || settings::deepseek().is_some(), voice_button))
                                .child(button::icon("↑", "Send", can_send).on_press(submit)),
                        ),
                )
                // While the microphone works, the card is veiled from its own
                // middle: the meter as it listens, three dots while the provider
                // writes the recording down. The veil is thin enough to read
                // through, and takes no presses.
                .child(when(
                    move || {
                        let voice = aedt_bridge::voice::state().get();

                        voice.recording || voice.transcribing
                    },
                    listening,
                )),
        )
}

/// The slash token the caret is in: `/` at the start of a word, and what has
/// been typed after it up to the caret.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Slash {
    /// Where the `/` starts, in bytes.
    start: usize,
    /// Where the token ends, in bytes: the next whitespace, or the draft's end.
    end: usize,
    /// What follows the `/`, up to the caret.
    query: String,
}

impl Slash {
    fn at(text: &str, caret: u32) -> Option<Self> {
        let caret = byte_offset(text, caret);
        let mut start = 0;
        for (index, ch) in text.char_indices() {
            if index >= caret {
                break;
            }
            if ch.is_whitespace() {
                start = index + ch.len_utf8();
            }
        }
        if caret <= start || !text[start..].starts_with('/') {
            return None;
        }
        let end = text[caret..]
            .find(char::is_whitespace)
            .map_or(text.len(), |offset| caret + offset);
        let query = &text[start + 1..caret];
        let query = query.strip_prefix("skill:").unwrap_or(query);

        Some(Self {
            start,
            end,
            query: query.to_owned(),
        })
    }
}

/// The byte at `utf16` in `text`, the units an input reports its caret in.
fn byte_offset(text: &str, utf16: u32) -> usize {
    let mut units = 0;
    for (index, ch) in text.char_indices() {
        if units == utf16 {
            return index;
        }
        units += ch.len_utf16() as u32;
        if units > utf16 {
            return index;
        }
    }
    text.len()
}

fn utf16_len(text: &str) -> u32 {
    text.encode_utf16().count() as u32
}

/// The menu above the composer while the caret is in a slash token. Its first
/// section lists the skills the reader and the conversation's workspace have;
/// the query narrows them anywhere in the id, and choosing one takes the token
/// out and puts the skill chip before the field. The keys walk the rows while
/// it shows: Control+P up, Control+N down, Return for the row the walk is on.
fn slash_menu(
    draft: Signal<String>,
    caret: Signal<u32>,
    slash: Memo<Option<Slash>>,
    open: Signal<bool>,
    skills: Vec<skills::Skill>,
    selected: Signal<Option<skills::Skill>>,
    field: ElementRef,
) -> impl IntoElement {
    // A handle per skill's row, by the skill's id: the walk brings the row it
    // moved to into view, as the catalog is longer than the menu's height.
    let rows = Rc::new(
        skills
            .iter()
            .map(|skill| (skill.id.clone(), element_ref()))
            .collect::<Vec<(String, ElementRef)>>(),
    );
    let choices = computed(move || {
        let query = slash.with(|slash| {
            slash
                .as_ref()
                .map(|slash| slash.query.to_lowercase())
                .unwrap_or_default()
        });
        skills
            .iter()
            .filter(|skill| skills::matches(skill, &query))
            .cloned()
            .collect::<Vec<_>>()
    });
    // The row the walk is on: the first the query shows, until the keys move
    // it.
    let active = signal(0usize);
    // Another query, and a fresh opening, start the walk at the first row.
    effect(move || {
        choices.with(|_| ());
        open.with(|_| ());
        active.set(0);
    });
    // The row the walk moved to comes into view.
    effect({
        let rows = Rc::clone(&rows);
        move || {
            let walked =
                choices.with(|choices| choices.get(active.get()).map(|skill| skill.id.clone()));
            let row = walked.and_then(|walked| {
                rows.iter()
                    .find(|(id, _)| *id == walked)
                    .map(|(_, row)| *row)
            });
            if let Some(row) = row {
                row.reveal(RevealOptions::default().vertical(ScrollAlignment::Nearest));
            }
        }
    });
    // The keys walk the rows while the menu shows them. They are bound while
    // it is open only, so the field keeps its Return for sending otherwise.
    effect(move || {
        if !open.get() {
            return;
        }
        let keys = KeyOptions {
            when: When::Always,
            repeat: true,
            for_focus: true,
            ..Default::default()
        };
        let step = move |up: bool| {
            let count = choices.with(Vec::len);
            if count == 0 {
                return;
            }
            let at = active.get_untracked();
            let next = if up {
                at.saturating_sub(1)
            } else {
                (at + 1).min(count - 1)
            };
            active.set(next);
        };
        on_key_with("ctrl+p", keys, move |_| step(true));
        on_key_with("ctrl+n", keys, move |_| step(false));
        if choices.with(Vec::is_empty) {
            return;
        }
        on_key_with(
            "enter",
            KeyOptions {
                repeat: false,
                ..keys
            },
            move |_| {
                let walked = choices.with(|choices| choices.get(active.get_untracked()).cloned());
                if let Some(walked) = walked {
                    choose_skill(draft, caret, slash, walked, selected, field);
                }
            },
        );
    });

    let content =
        view()
            .role(AccessibilityRole::Menu)
            .min_w(px(sizes::PICKER_MIN_W))
            .gap_1()
            .child(menu::heading("Skills"))
            .child(when(
                move || choices.with(Vec::is_empty),
                move || menu::note("No skills found"),
            ))
            .child(
                scroll()
                    .max_h(px(sizes::SKILLS_MAX_H))
                    .scrollbar(false)
                    .child(each(
                        move || choices.get(),
                        |skill| skill.id.clone(),
                        move |skill, at| {
                            let (chosen, id, source) = skill.with(|skill| {
                                (
                                    skill.clone(),
                                    skill.id.clone(),
                                    SharedString::from(skill.source.label()),
                                )
                            });
                            let row = rows
                                .iter()
                                .find(|(known, _)| *known == id)
                                .map(|(_, row)| *row);
                            let lit = move || active.get() == at.get();
                            let entry = menu::entry(
                                icon::sparkle(14.0),
                                SharedString::from(id),
                                source,
                                lit,
                            )
                            .on_press(move || {
                                choose_skill(draft, caret, slash, chosen.clone(), selected, field)
                            });
                            match row {
                                Some(row) => entry.element_ref(&row),
                                None => entry,
                            }
                        },
                    )),
            );

    menu::popover(
        open,
        view().w(px(0.0)).h(px(0.0)),
        Placement::Top,
        Align::Start,
        content,
    )
}

fn choose_skill(
    draft: Signal<String>,
    caret: Signal<u32>,
    slash: Memo<Option<Slash>>,
    chosen: skills::Skill,
    selected: Signal<Option<skills::Skill>>,
    field: ElementRef,
) {
    let Some(token) = slash.get_untracked() else {
        return;
    };
    let text = draft.get_untracked();
    let next = format!("{}{}", &text[..token.start], &text[token.end..]);
    let next_caret = utf16_len(&next[..token.start]);

    draft.set(next);
    caret.set(next_caret);
    selected.set(Some(chosen));
    field.focus();
    // The value and the caret arrive in the same commit; setting the selection
    // after it keeps the caret after the space, ready for the arguments.
    set_timeout(Duration::from_millis(0), move || {
        field.set_selection(next_caret, next_caret);
    });
}

/// The button that opens the file dialog: what it picks joins the next message,
/// and the field takes the keys back once the dialog closes.
fn attach_button(
    files: Signal<Vec<PathBuf>>,
    field: ElementRef,
    made: Signal<u32>,
) -> impl IntoElement {
    button::quiet_icon(icon::plus(16.0), "Attach files").on_press(move || {
        let picked = pick_paths(OpenDialog::files().multiple(true).button_label("Attach"));
        spawn(async move {
            match picked.await {
                Ok(Some(paths)) => files.update(|files| {
                    for path in paths {
                        if !files.contains(&path) {
                            files.push(path);
                        }
                    }
                }),
                Ok(None) => {}
                Err(why) => eprintln!("attachment: the file dialog failed: {why}"),
            }
            // The panel hands the window back as its sheet ends, and the field
            // it left behind can sit out of its box: drawn at the top of the
            // pane's content, and deaf to presses where it should be. Making
            // the field again puts it back in the card, and `auto_focus` gives
            // it the keys there; the ask below is the spare for a hand-back
            // that lands after the new one is made.
            made.update(|made| *made += 1);
            set_timeout(Duration::from_millis(300), move || field.focus());
        });
    })
}

/// One file the next message carries: an image as its own picture, any other
/// file as its name; a press takes it out.
fn attachment_chip(path: ReadSignal<PathBuf>, files: Signal<Vec<PathBuf>>) -> impl IntoElement {
    let picked = path.with_untracked(|path| path.clone());
    let name = attachment::file_name(&picked);
    let picture = attachment::is_image(&picked);
    let source = SharedString::from(picked.to_string_lossy().into_owned());
    let remove = move || files.update(|files| files.retain(|file| *file != picked));

    if picture {
        attachment::thumbnail(source, name, remove).into_element()
    } else {
        attachment::chip(name).on_press(remove).into_element()
    }
}

/// How many bars the meter has.
const WAVE_BARS: usize = 13;

/// The bars the field shows while the microphone listens: the middle one
/// tallest, and the ends a fifth of it.
const WAVE_PROFILE: [f32; WAVE_BARS] = [
    0.15, 0.3, 0.5, 0.78, 1.0, 0.62, 0.92, 0.62, 1.0, 0.78, 0.5, 0.3, 0.15,
];

/// One bar's width, the gap beside it, and the shortest and tallest it gets.
const WAVE_BAR: f32 = 3.0;
const WAVE_GAP: f32 = 2.0;
const WAVE_MIN: f32 = 5.0;
const WAVE_MAX: f32 = 36.0;

/// The dots that wait for the provider's answer: how many, how round, how far
/// apart, and how fast the wave runs along them (a fifth of a radian a frame,
/// so a turn takes about a second).
const DOT_COUNT: u8 = 3;
const DOT_SIZE: f32 = 6.0;
const DOT_GAP: f32 = 5.0;
const DOT_STEP: f32 = 0.2;
const DOT_TURN_3: f32 = std::f32::consts::TAU / 3.0;

/// The veil over the card while the microphone works, its meter or its dots in
/// the card's middle. The veil is thin enough to read the card through, and
/// takes no presses: what is under it stays in sight and still works.
fn listening() -> impl IntoElement {
    let voice = aedt_bridge::voice::state();

    view()
        .absolute()
        .top(px(0.0))
        .bottom(px(0.0))
        .left(px(0.0))
        .right(px(0.0))
        .items_center()
        .justify_center()
        .bg(move || theme().card.opacity(0.8))
        .pointer_events(PointerEvents::None)
        .child(when(move || voice.get().recording, meter))
        .child(when(move || voice.get().transcribing, dots))
}

/// The bars of the meter: the one thing the veil shows while the microphone
/// listens.
fn meter() -> impl IntoElement {
    let meter = aedt_bridge::voice::meter();
    let mut bars = view().flex_row().items_center().gap(px(WAVE_GAP));
    for index in 0..WAVE_BARS {
        bars = bars.child(bar(index, meter));
    }

    bars
}

/// Three dots, the next one lit in turn, while the provider writes the
/// recording down.
fn dots() -> impl IntoElement {
    let dots = aedt_bridge::voice::dots();
    let mut row = view().flex_row().items_center().gap(px(DOT_GAP));
    for index in 0..DOT_COUNT {
        row = row.child(dot(index, dots));
    }

    row
}

/// One dot of the three: its light comes and goes as the wave passes it, so
/// they brighten and dim rather than switch.
fn dot(index: u8, dots: Signal<aedt_bridge::voice::Dots>) -> impl IntoElement {
    view()
        .w(px(DOT_SIZE))
        .h(px(DOT_SIZE))
        .rounded_full()
        .bg(move || theme().muted_foreground)
        .opacity(move || lit(index, dots.get().0))
}

/// How lit the dot at `index` is at `frame`: a wave that runs along the three,
/// each a third of a turn behind the one before it.
fn lit(index: u8, frame: u32) -> f32 {
    let phase = frame as f32 * DOT_STEP + index as f32 * DOT_TURN_3;
    let wave = (phase.sin() * 0.5 + 0.5).powi(2);

    0.25 + 0.75 * wave
}

/// One bar, `index` from the start, as tall as the meter and its place in the
/// profile say.
fn bar(index: usize, meter: Signal<aedt_bridge::voice::Meter>) -> impl IntoElement {
    view()
        .w(px(WAVE_BAR))
        .rounded_full()
        .bg(move || theme().muted_foreground)
        .h(move || px(height(index, meter.get())))
}

/// How tall the bar at `index` stands for `meter`: the profile, the loudness,
/// and a ripple that travels along the row as the measurements come.
fn height(index: usize, meter: aedt_bridge::voice::Meter) -> f32 {
    let level = 0.12 + 0.88 * meter.level.clamp(0.0, 1.0);
    let ripple = 0.55 + 0.45 * (meter.frame as f32 * 0.55 + index as f32 * 1.1).sin();

    (WAVE_MIN + (WAVE_MAX - WAVE_MIN) * WAVE_PROFILE[index] * level * ripple)
        .clamp(WAVE_MIN, WAVE_MAX)
}

/// The microphone beside the model: a press starts recording, and the next one
/// has the provider write down what was said.
fn voice_button() -> impl IntoElement {
    let voice = aedt_bridge::voice::state();

    button::ghost_icon(icon::mic(16.0), "Voice input")
        .text_color(move || {
            if voice.get().recording {
                theme().primary
            } else {
                theme().muted_foreground
            }
        })
        .accessibility_label(move || {
            let label = if voice.get().recording {
                "Stop recording"
            } else {
                "Voice input"
            };

            Some(SharedString::from(label))
        })
        .disabled(move || voice.get().transcribing)
        .on_press(aedt_bridge::voice::toggle)
}

/// The model and the effort the next reply asks: each row names what it holds,
/// and the list it opens holds the choices.
fn model_picker() -> impl IntoElement {
    let query = signal(String::new());
    // The field that takes the keys as the list opens.
    let search = element_ref();
    // The menu's rows are plain presses, which leave the search's keys alone:
    // the app closes it when one is chosen.
    let open = signal(false);

    menu::controlled(
        open,
        menu::label_trigger(
            move || settings::selected().label,
            move || SharedString::from(effort_label(settings::effort())),
        )
        .disabled(move || settings::enabled_models().is_empty()),
        Placement::Top,
        Align::End,
        view()
            .child(
                menu::submenu(
                    "Model",
                    move || settings::selected().label,
                    view()
                        .min_w(px(sizes::PICKER_MIN_W))
                        .gap_1()
                        // The row that opened it takes no focus (a pointer
                        // over it would take the field's), so the keys stay
                        // in the field as the list is searched.
                        .child(
                            menu::search(query, "Search models…")
                                .auto_focus(true)
                                .element_ref(&search),
                        )
                        // The models scroll in their own view under the field,
                        // so a wheel over them never takes the field's keys.
                        .child(
                            scroll()
                                .max_h(px(sizes::PICKER_MAX_H))
                                .scrollbar(false)
                                .child(model_choices(query, open)),
                        ),
                )
                .on_open_change(move |event: &SubmenuEvent| {
                    let SubmenuEvent::OpenChange(open, _) = event;
                    if *open {
                        // The popup is made in this commit: the field takes
                        // the keys once it is there.
                        set_timeout(Duration::from_millis(50), move || search.focus());
                    } else {
                        // Each opening searches from the start again.
                        query.set(String::new());
                    }
                }),
            )
            .child(menu::submenu(
                "Effort",
                move || SharedString::from(effort_label(settings::effort())),
                effort_choices(),
            )),
    )
}

/// The models the settings offer, grouped under the provider that serves them
/// and narrowed to `query` (every one while it is empty), the chosen one
/// checked.
fn model_choices(query: Signal<String>, open: Signal<bool>) -> impl IntoElement {
    each(
        move || {
            let query = query.with(|query| query.trim().to_lowercase());
            let mut sections: Vec<ModelSection> = Vec::new();
            for choice in settings::enabled_models() {
                if !query.is_empty() && !choice.label.as_str().to_lowercase().contains(&query) {
                    continue;
                }
                match sections.last_mut() {
                    Some(section) if section.provider == choice.provider => {
                        section.choices.push(choice);
                    }
                    _ => sections.push(ModelSection {
                        provider: choice.provider,
                        name: choice.provider_name.clone(),
                        choices: vec![choice],
                    }),
                }
            }
            sections
        },
        |section| section.provider,
        move |section, _| {
            view()
                .w_full()
                .gap_1()
                .child(menu::heading(move || {
                    section.with(|section| section.name.clone())
                }))
                .child(each(
                    move || section.with(|section| section.choices.clone()),
                    |choice| choice.id.clone(),
                    move |choice, _| {
                        menu::option(
                            move || choice.with(|choice| choice.label.clone()),
                            move || {
                                let selected = settings::selected();
                                choice.with(|choice| {
                                    choice.provider == selected.provider && choice.id == selected.id
                                })
                            },
                        )
                        .on_press(move || {
                            let (provider, id) =
                                choice.with(|choice| (choice.provider, choice.id.clone()));
                            settings::select_model(provider, id.as_str());
                            open.set(false);
                        })
                    },
                ))
        },
    )
}

/// The models one provider serves, as the picker lists them under its name.
#[derive(Clone, PartialEq)]
struct ModelSection {
    provider: u32,
    name: SharedString,
    choices: Vec<settings::Choice>,
}

/// The efforts a reply can ask for, the weakest first.
fn effort_choices() -> impl IntoElement {
    view()
        .min_w(px(sizes::EFFORT_W))
        .gap_1()
        .child(effort_choice(Effort::Default))
        .child(effort_choice(Effort::Low))
        .child(effort_choice(Effort::Medium))
        .child(effort_choice(Effort::High))
}

fn effort_choice(effort: Effort) -> impl IntoElement {
    menu::choice(effort_label(effort), move || settings::effort() == effort)
        .on_select(move || settings::select_effort(effort))
}

/// What `effort` is called in the picker.
fn effort_label(effort: Effort) -> &'static str {
    match effort {
        Effort::Default => "Default",
        Effort::Low => "Low",
        Effort::Medium => "Medium",
        Effort::High => "High",
    }
}
