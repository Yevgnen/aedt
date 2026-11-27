//! The composer: the card the reader writes in, and the model and effort the
//! next reply asks.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use aedt_bridge::{McpState, McpStatus};
use aedt_provider::Effort;
use aedt_settings as settings;
use aedt_store as store;
use aedt_ui::{attachment, button, icon, menu, sizes, surface, tokens};
use nsh_base::{
    SubmenuEvent,
    rich_editor::{
        extensions::suggestion::{
            SuggestionRange, SuggestionState, insert_mention, suggestion_state,
        },
        model::Attrs,
        view::{EditorSession, rich_editor},
    },
    theme,
};
use nsh_core::{file_dialog::OpenDialog, keymap::When, prelude::*};
use serde_json::Value;

mod prompt;
mod skills;

pub(super) fn composer(session_id: u32) -> impl IntoElement {
    let Some(editor) = prompt::session() else {
        return view()
            .pb_2()
            .child(menu::note("The composer could not be made."));
    };
    // The files the next message carries, in the order they were picked.
    let files = signal(Vec::<PathBuf>::new());
    // What the next message sends, as it will send it: the skills the reader
    // put among the words, then the words.
    let draft = signal(String::new());
    let can_send = move || {
        !draft.with(|draft| draft.trim().is_empty()) || files.with(|files| !files.is_empty())
    };
    let field = element_ref();
    let submit = {
        let editor = editor.clone();
        move || {
            let text = draft.get_untracked();
            let attached = files.get_untracked();
            if text.trim().is_empty() && attached.is_empty() {
                return;
            }
            aedt_bridge::ask(session_id, &text, &attached);
            files.set(Vec::new());
            draft.set(String::new());
            prompt::clear(&editor);
        }
    };
    // Why a voice attempt failed; the status bar under the card shows it until
    // it has been read.
    let notice = signal(Option::<SharedString>::None);
    // What the microphone wrote down joins the words at the caret, after a
    // space while the words before it do not end in one.
    effect({
        let editor = editor.clone();
        move || {
            let voice = aedt_bridge::voice::state().get();

            if let Some(heard) = voice.heard.clone() {
                let said = prompt::words(editor.state().doc());
                let mut words = String::new();
                if !said.is_empty() && !said.ends_with(char::is_whitespace) {
                    words.push(' ');
                }
                words.push_str(&heard);
                prompt::type_words(&editor, &words);
                aedt_bridge::voice::take();
            }
            if voice.error != notice.get_untracked() {
                let error = voice.error.clone();
                notice.set(error.clone());
                if error.is_some() {
                    set_timeout(Duration::from_secs(6), aedt_bridge::voice::take);
                }
            }
        }
    });
    // Opening a conversation puts the reader in the composer: the editor takes
    // the keys once it is on screen.
    set_timeout(Duration::from_millis(50), {
        let editor = editor.clone();
        move || editor.focus()
    });
    // How many times the editor has been made. An editor made after the file
    // panel is gone comes back in its own box, and takes the keys there: the
    // one the pick left behind can sit out of it, drawn at the top of the
    // pane's content where a press no longer reaches it.
    let made = signal(0u32);

    view()
        .pb_2()
        .gap_2()
        .child(composer_card(
            session_id,
            editor,
            draft,
            files,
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

/// The floating composer: a rounded card whose words sit on top and whose
/// round send button sits in the toolbar row below. The card is the frame:
/// the editor inside is borderless, and the card's own edge is a whisper with a
/// shadow under it, not a ring that lights up.
/// The editor's handle and the generation that keeps it in the card, kept
/// together as `composer_card` passes them on.
#[derive(Clone, Copy)]
struct ComposerHandle {
    field: ElementRef,
    made: Signal<u32>,
}

fn composer_card(
    session_id: u32,
    editor: EditorSession,
    draft: Signal<String>,
    files: Signal<Vec<PathBuf>>,
    can_send: impl Fn() -> bool + Copy + 'static,
    submit: impl Fn() + Clone + 'static,
    handle: ComposerHandle,
) -> impl IntoElement {
    let ComposerHandle { field, made } = handle;
    // What the editor holds changed: the menu reads the suggestion the slash
    // brings from it, and the message the card sends from the same commit.
    let rev = signal(0u64);
    let slash = {
        let editor = editor.clone();
        computed(move || {
            rev.get();
            suggestion_state(&editor.state(), prompt::SLASH)
        })
    };
    // The menu the query opens, and closes when the trigger leaves the words.
    let slash_open = signal(false);
    effect(move || {
        let show = slash.with(|slash| slash.as_ref().is_some_and(|slash| slash.active));
        if show != slash_open.get_untracked() {
            slash_open.set(show);
        }
    });
    let skills = skills::load(store::session_path(session_id).as_deref().map(Path::new));
    // Whether the editor holds the keyboard focus: Return sends the message then,
    // and nowhere else in the window. Control+Return breaks the line as
    // Shift+Return does, and so does neither sending.
    let focused = signal(true);
    effect({
        let submit = submit.clone();
        let editor = editor.clone();
        move || {
            if !focused.get() || slash_open.get() {
                return;
            }
            let submit = submit.clone();
            on_key_with(
                "enter",
                KeyOptions {
                    when: When::Always,
                    repeat: false,
                    for_focus: true,
                    over_focused: true,
                    ..Default::default()
                },
                move |_| submit(),
            );
            let editor = editor.clone();
            on_key_with(
                "ctrl+enter",
                KeyOptions {
                    when: When::Always,
                    repeat: false,
                    over_focused: true,
                    ..Default::default()
                },
                move |_| prompt::line_break(&editor),
            );
        }
    });

    surface::card(surface::Surface::Composer)
        .p(px(sizes::CARD_PADDING))
        .child(slash_menu(editor.clone(), slash, slash_open, skills))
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
                        .child(view().flex_1().min_w(px(0.0)).child(dynamic({
                            let editor = editor.clone();
                            move || {
                                let made = made.get();
                                let editor = editor.clone();
                                let shown = editor.clone();
                                untracked(|| {
                                    rich_editor()
                                        .editor(editor)
                                        .placeholder("Ask anything, explore together")
                                        .accessibility_label("Message")
                                        .auto_focus(true)
                                        .classes(prompt::classes())
                                        .styles(prompt::styles())
                                        .element_ref(&field)
                                        .min_h(px(sizes::COMPOSER_MIN))
                                        .key(format!("composer-{made}"))
                                        .on_change(move |_: &_| {
                                            rev.update(|rev| *rev += 1);
                                            draft.set(prompt::message(shown.state().doc()));
                                        })
                                        .on_selection_change(move |_: &_| {
                                            rev.update(|rev| *rev += 1)
                                        })
                                        .on_focus(move || focused.set(true))
                                        .on_blur(move || focused.set(false))
                                })
                            }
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
                        .child(attach_button(files, editor, made))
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

/// The menu above the composer while the reader types a slash in it. Its first
/// section lists the skills the reader and the conversation's workspace have;
/// the query narrows them anywhere in the id, and choosing one puts the skill's
/// chip where the reader typed it, among the words. The keys walk the rows while
/// it shows: Control+P up, Control+N down, Return for the row the walk is on.
fn slash_menu(
    editor: EditorSession,
    slash: Memo<Option<Arc<SuggestionState>>>,
    open: Signal<bool>,
    skills: Vec<skills::Skill>,
) -> impl IntoElement {
    // A handle per skill's row, by the skill's id: the walk brings the row it
    // moved to into view, as the catalog is longer than the menu's height.
    let rows = Rc::new(
        skills
            .iter()
            .map(|skill| (skill.id.clone(), element_ref()))
            .collect::<Vec<(String, ElementRef)>>(),
    );
    let query = computed(move || {
        slash.with(|slash| {
            slash
                .as_ref()
                .and_then(|slash| slash.query.clone())
                .unwrap_or_default()
                .to_lowercase()
        })
    });
    let choices = computed(move || {
        let query = query.get();
        let query = query.strip_prefix("skill:").unwrap_or(query.as_str());
        skills
            .iter()
            .filter(|skill| skills::matches(skill, query))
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
    // it is open only, so the editor keeps its Return for sending otherwise.
    effect({
        let editor = editor.clone();
        move || {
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
            let editor = editor.clone();
            on_key_with(
                "enter",
                KeyOptions {
                    repeat: false,
                    ..keys
                },
                move |_| {
                    let walked =
                        choices.with(|choices| choices.get(active.get_untracked()).cloned());
                    if let Some(walked) = walked {
                        place(editor.clone(), &walked);
                    }
                },
            );
        }
    });

    let content = view()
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
                        let editor = editor.clone();
                        let entry =
                            menu::entry(icon::sparkle(14.0), SharedString::from(id), source, lit)
                                .on_press(move || place(editor.clone(), &chosen));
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

/// Puts `chosen`'s chip over the slash token the reader typed, as a mention
/// among the words, and leaves the caret after it, ready for what the skill
/// runs on.
fn place(editor: EditorSession, chosen: &skills::Skill) {
    let state = editor.state();
    let Some(slash) = suggestion_state(&state, prompt::SLASH).filter(|slash| slash.active) else {
        return;
    };

    let mut attrs = Attrs::new();
    attrs.insert("id".to_owned(), Value::from(chosen.id.clone()));
    let range = SuggestionRange::new(slash.range.from, slash.range.to);
    let mut placed = None;
    if insert_mention(prompt::SKILL, range, attrs)(&state, Some(&mut |tr| placed = Some(tr)))
        && let Some(tr) = placed
    {
        let _ = editor.dispatch(tr);
    }
    editor.focus();
}

/// The button that opens the file dialog: what it picks joins the next message,
/// and the editor takes the keys back once the dialog closes.
fn attach_button(
    files: Signal<Vec<PathBuf>>,
    editor: EditorSession,
    made: Signal<u32>,
) -> impl IntoElement {
    button::quiet_icon(icon::plus(16.0), "Attach files").on_press(move || {
        let editor = editor.clone();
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
            // The panel hands the window back as its sheet ends, and the editor
            // it left behind can sit out of its box: drawn at the top of the
            // pane's content, and deaf to presses where it should be. Making
            // the editor again puts it back in the card, and `auto_focus` gives
            // it the keys there; the ask below is the spare for a hand-back
            // that lands after the new one is made.
            made.update(|made| *made += 1);
            set_timeout(Duration::from_millis(300), move || editor.focus());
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
