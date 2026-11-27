//! The composer's words: a rich editor over them, with a skill's chip sitting
//! among the text where the reader put it.

use std::sync::{Arc, OnceLock};

use aedt_ui::{skill, tokens};
use nsh_base::{
    rich_editor::{
        extensions::{
            kit, starter,
            suggestion::{SuggestionOptions, SuggestionTrigger, mention_node, suggestion},
        },
        model::{Fragment, Node, Schema},
        state::{AllSelection, EditorState, EditorStateConfig},
        view::{
            EditorSession, NodeView, NodeViewCx, NodeViews, RichEditorClasses, RichEditorStyles,
        },
    },
    text_view::PartStyle,
};
use nsh_core::{
    element::{Style, StyleRefinement},
    prelude::*,
};
use serde_json::Value;

/// The node type a skill becomes, a chip among the words.
pub(super) const SKILL: &str = "skill";

/// The slash menu's suggestion key.
pub(super) const SLASH: &str = "slash";

/// The composer's editor: the reader's words, a chip for each skill they put
/// among them, and the slash menu that puts one there. `None` when the fixed
/// schema cannot be made into a state, which is a programming error no card
/// can be drawn for.
pub(super) fn session() -> Option<EditorSession> {
    let schema = schema();
    let mut options = SuggestionOptions::default();
    options.key = SLASH.to_owned();
    let mut trigger = SuggestionTrigger::default();
    trigger.char = "/".to_owned();
    trigger.allowed_prefixes = Some(vec![" ".to_owned(), "\n".to_owned()]);
    options.trigger = trigger;

    let mut plugins = starter::plugins(&schema);
    // Nothing typed turns into markup: `# ` headings, `- ` lists, `**x**` bold,
    // `--` em dashes and `---` rules are all the starter's input rules, which a
    // chat box has no use for. They are collected into the one plugin whose
    // key names them.
    plugins.retain(|plugin| !plugin.key().name().starts_with("inputRules"));
    plugins.push(suggestion(options));

    let state = EditorState::create(EditorStateConfig::new(schema).plugins(plugins)).ok()?;

    Some(EditorSession::new(
        state,
        NodeViews::new().with(SKILL, Arc::new(Mention)),
    ))
}

/// Empties the document a sent message leaves behind, with the caret back in
/// the empty paragraph the editor starts from.
pub(super) fn clear(editor: &EditorSession) {
    let state = editor.state();
    let mut tr = state.tr();
    tr.set_selection(AllSelection::new(state.doc()).into());
    match state
        .schema()
        .node("paragraph", None, Fragment::empty(), vec![])
    {
        Ok(paragraph) => {
            tr.replace_selection_with(paragraph, false);
        }
        Err(_) => {
            tr.delete_selection();
        }
    }
    let _ = editor.dispatch(tr);
    editor.focus();
}

/// Types `words` at the caret, as the platform would: what the microphone wrote
/// down lands among the words the reader is writing.
pub(super) fn type_words(editor: &EditorSession, words: &str) {
    let state = editor.state();
    let mut tr = state.tr();
    tr.insert_text(words, None, None);
    let _ = editor.dispatch(tr);
}

/// A line break at the caret, the one Shift-Return makes: what Control+Return
/// does in the card, where Return sends.
pub(super) fn line_break(editor: &EditorSession) {
    let state = editor.state();
    let schema = state.schema();
    let Some((_, command)) = kit::hard_break_keys(schema, true).into_iter().next() else {
        return;
    };
    editor.run(&command);
}

/// The document's text at the composer's size: `text_sm`'s 14 points, which the
/// editor's parts do not take from the card around them.
pub(super) fn classes() -> RichEditorClasses {
    let mut classes = RichEditorClasses::default();
    classes.nodes = Some([("paragraph".to_owned(), "text-[14px]".to_owned())].into());
    classes
}

/// The words the composer shows while it is empty, in the quiet ink a thought's
/// text does.
pub(super) fn styles() -> RichEditorStyles {
    let mut styles = RichEditorStyles::default();
    // The caret is drawn centred on the text's position and the editor clips
    // its content box: at x = 0 half of it falls outside, and an empty
    // composer shows a thin sliver where a written one shows the whole caret.
    // A point of padding puts the first character far enough in.
    styles.content = Some(PartStyle::from(Style::from(
        StyleRefinement::default().pl(px(1.0)),
    )));
    styles.placeholder = Some(PartStyle::from(Style::from(
        StyleRefinement::default().text_color(tokens::caption()),
    )));
    styles
}

/// What the message sends: the reader's words, each skill standing where they
/// put it as the `/skill:<id>` command it runs.
pub(super) fn message(doc: &Node) -> String {
    let mut words = String::new();
    walk(doc, &mut words, true);

    words.trim().to_owned()
}

/// The document's words alone, each skill left out: what the microphone's
/// words come after.
pub(super) fn words(doc: &Node) -> String {
    let mut words = String::new();
    walk(doc, &mut words, false);

    words.trim_end().to_owned()
}

/// `node`'s words into `words`; with `skills`, each skill stands in them as the
/// `/skill:<id>` command it runs.
fn walk(node: &Node, words: &mut String, skills: bool) {
    if let Some(text) = node.text() {
        words.push_str(text);
        return;
    }

    match node.ty().name() {
        SKILL if skills => {
            words.push_str("/skill:");
            words.push_str(&skill_of(node));
        }
        SKILL => {}
        "hardBreak" => words.push('\n'),
        _ => {
            for child in node.content().iter() {
                walk(child, words, skills);
            }
            if node.is_textblock() {
                words.push('\n');
            }
        }
    }
}

/// The skill `node` names.
fn skill_of(node: &Node) -> String {
    node.attrs()
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// The schema: the starter's types, and the mention a skill becomes.
fn schema() -> Schema {
    static SCHEMA: OnceLock<Schema> = OnceLock::new();

    SCHEMA
        .get_or_init(|| {
            let mut spec = starter::schema_spec();
            spec.nodes.push(mention_node(SKILL, "/"));
            // The starter's own schema when the mention cannot join it: the
            // composer keeps the words it is given, without the chips.
            Schema::new(spec).unwrap_or_else(|_| starter::schema())
        })
        .clone()
}

/// A skill among the words: the chip the transcript shows, where the reader
/// put it. The editor deletes it with the text around it, as Backspace over an
/// atom does.
struct Mention;

impl NodeView for Mention {
    fn create(&self, _cx: &NodeViewCx, node: &Node) -> AnyElement {
        skill::label(SharedString::from(skill_of(node))).into_element()
    }
}
