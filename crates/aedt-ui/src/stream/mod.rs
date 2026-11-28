//! A reply, a thought and a call's data, revealed a token at a time: the word
//! that just arrived fades in where it lands, so the text reads as written
//! rather than as refreshed. The look and the motion are FlowToken's: words,
//! images and badges are revealed in reading order, each with its own
//! entrance, and the prose keeps the app's own typography.

mod tokenize;

use std::time::Duration;

use nsh_base::theme;
use nsh_core::{LineHeight, element::Image as ImageElement, prelude::*};

use crate::{MESSAGE_LINE, code, sizes, tokens};

use tokenize::{BlockKind, Doc, Item, Kind, Picture, Style, Token};

/// The space between a document's blocks, as `text_view` keeps it.
pub(crate) const BLOCK_GAP: f32 = 11.25;

/// A paragraph's size: a message's prose, one point over the compact text.
const BODY: f32 = 14.0;

/// A code block's size, and the multiple of it its lines take: a call's panel
/// measures the lines it keeps in view against them.
pub const CODE_SIZE: f32 = 12.0;
pub const CODE_LINE: f32 = 1.45;

/// How a list indents its items and the room its marker keeps.
const LIST_INDENT: f32 = 20.0;
const ITEM_GAP: f32 = 4.0;
const MARKER: f32 = 16.0;

/// How much of a backlog the stream drains each tick: a burst of text appears
/// in a cascade over about two seconds instead of one word every tick.
const CATCH_UP: f32 = 8.0;

/// How the incoming text is split for its animation.
#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum Separator {
    Word,
    Char,
    Diff,
}

/// The animations FlowToken offers, as it names them.
#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum Animation {
    None,
    FadeIn,
    BlurIn,
    DropIn,
    SlideUp,
    FadeAndScale,
    BounceIn,
    Elastic,
    Highlight,
    BlurAndSharpen,
    Wave,
    SlideInFromLeft,
    ColorTransition,
    RotateIn,
    Pulse,
}

/// The CSS timing functions the demo offers.
#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum Timing {
    EaseInOut,
    EaseIn,
    EaseOut,
    Linear,
}

impl Timing {
    fn easing(self) -> Easing {
        match self {
            Self::EaseInOut => Easing::EaseInOut,
            Self::EaseIn => Easing::EaseIn,
            Self::EaseOut => Easing::EaseOut,
            Self::Linear => Easing::Linear,
        }
    }
}

/// Everything the stream's look is made of.
#[derive(Clone, Copy)]
struct Settings {
    separator: Separator,
    speed: f32,
    animation: Animation,
    duration: f32,
    timing: Timing,
}

/// The demo's defaults: diff, 30 tokens per second, Fade In, 0.6s, ease-in-out.
const SETTINGS: Settings = Settings {
    separator: Separator::Diff,
    speed: 30.0,
    animation: Animation::FadeIn,
    duration: 0.6,
    timing: Timing::EaseInOut,
};

/// Markdown that is still arriving, revealed a token at a time.
pub fn markdown(
    markdown: impl Fn() -> SharedString + Copy + 'static,
    streaming: impl Fn() -> bool + Copy + 'static,
) -> View {
    let doc = computed(move || tokenize::markdown(markdown().as_str(), streaming()));

    document(doc, Typo::body(), Reveal::Now, streaming)
}

/// Plain text that is still arriving, revealed a token at a time: a thought.
pub fn plain(
    text: impl Fn() -> SharedString + Copy + 'static,
    live: impl Fn() -> bool + Copy + 'static,
) -> View {
    let doc = computed(move || tokenize::plain(text().as_str()));

    document(doc, Typo::thinking(), Reveal::Now, live)
}

/// A stretch of data as one code block: revealed a token at a time while it is
/// live, and shown whole once it is not — a call's arguments as they arrive,
/// and the same arguments the reader opens after the call ended.
pub fn code(
    value: impl Fn() -> SharedString + Copy + 'static,
    live: impl Fn() -> bool + Copy + 'static,
) -> View {
    let doc = computed(move || {
        let (text, json) = pretty(value().as_str());

        tokenize::code(&text, json.then_some("json"))
    });
    // A block that comes while its data still arrives plays its reveal; one
    // that comes after the data ended is already whole, and has nothing to play.
    let reveal = if live() { Reveal::Start } else { Reveal::Now };

    document(doc, Typo::code(), reveal, live)
}

/// `value` laid out as JSON when it parses as JSON, exactly as it came
/// otherwise, and whether it did.
fn pretty(value: &str) -> (String, bool) {
    match serde_json::from_str::<serde_json::Value>(value) {
        Ok(json) => (
            serde_json::to_string_pretty(&json).unwrap_or_else(|_| value.to_owned()),
            true,
        ),
        Err(_) => (value.to_owned(), false),
    }
}

/// Where the reveal starts: at the content already there, or before it.
#[derive(Clone, Copy)]
enum Reveal {
    /// A stream's history shows at once; only what arrives after it animates.
    Now,
    /// A panel animates from its first token each time it is shown.
    Start,
}

/// One block's typography.
#[derive(Clone, Copy)]
struct Typo {
    size: f32,
    line: f32,
    code: bool,
    nowrap: bool,
    family: &'static str,
    color: AdaptiveColor,
}

impl Typo {
    fn body() -> Self {
        Self {
            size: BODY,
            line: MESSAGE_LINE,
            code: false,
            nowrap: false,
            family: tokens::TEXT_FONT,
            color: theme().foreground,
        }
    }

    fn thinking() -> Self {
        Self {
            size: sizes::TEXT_COMPACT,
            line: MESSAGE_LINE,
            code: false,
            nowrap: false,
            family: tokens::TEXT_FONT,
            color: theme().foreground,
        }
    }

    fn code() -> Self {
        Self {
            size: CODE_SIZE,
            line: CODE_LINE,
            code: true,
            nowrap: true,
            family: code::MONO_FONT,
            color: theme().foreground,
        }
    }

    fn table() -> Self {
        Self {
            size: BODY,
            line: 1.55,
            code: false,
            nowrap: false,
            family: tokens::TEXT_FONT,
            color: theme().foreground,
        }
    }
}

/// What one document's drawing shares: the reveal, the typography of the
/// block being drawn, its depth in the list nesting, and the token before
/// which everything was on screen when the document was first drawn. Those
/// tokens do not play their entrance again when the reply settles or the row is
/// rebuilt; only what arrived after it does.
#[derive(Clone, Copy)]
struct Ctx {
    revealed: Signal<usize>,
    typo: Typo,
    depth: u8,
    animate_from: usize,
}

impl Ctx {
    fn deeper(self) -> Self {
        Self {
            depth: self.depth + 1,
            ..self
        }
    }

    fn with_typo(self, typo: Typo) -> Self {
        Self { typo, ..self }
    }

    /// The entrance a token mounting now plays, if it arrived after the
    /// document was first drawn.
    fn entering(&self, index: usize) -> Option<Motion> {
        if index < self.animate_from {
            return None;
        }

        enter_spec().map(|spec| motion().entering(spec))
    }
}

/// A document as its blocks, revealed in reading order.
fn document(
    doc: Memo<Doc>,
    typo: Typo,
    reveal: Reveal,
    live: impl Fn() -> bool + Copy + 'static,
) -> View {
    let initial = match reveal {
        Reveal::Now => doc.with_untracked(|doc| doc.count),
        Reveal::Start => 0,
    };
    let revealed = signal(initial);
    let cx = Ctx {
        revealed,
        typo,
        depth: 0,
        animate_from: initial,
    };
    reveal_chain(doc, revealed, live);
    let blocks = computed(move || doc.with(|doc| doc.blocks.clone()));

    view()
        .w_full()
        .flex_col()
        .gap(px(BLOCK_GAP))
        .text_size(px(typo.size))
        .line_height(LineHeight::Multiple(typo.line))
        .font_family(typo.family)
        .text_color(typo.color)
        .child(each(
            blocks,
            |block| block.key(),
            move |block, _| block_row(block, cx),
        ))
}

/// Reveals one token per tick until the document catches up with what arrived:
/// a stream that is still live waits for its next token, and one that ended
/// stops for good once it has shown everything.
fn reveal_chain(doc: Memo<Doc>, revealed: Signal<usize>, live: impl Fn() -> bool + Copy + 'static) {
    let task = spawn(async move {
        loop {
            let total = doc.with_untracked(|doc| doc.count);
            let shown = revealed.get_untracked();
            if shown >= total {
                if !live() {
                    break;
                }
                timer(period()).await;
                continue;
            }

            timer(period()).await;
            let total = doc.with_untracked(|doc| doc.count);
            let shown = revealed.get_untracked();
            if shown >= total {
                continue;
            }
            let backlog = (total - shown) as f32;
            let step = ((backlog / CATCH_UP).ceil() as usize).max(1);
            revealed.set((shown + step).min(total));
        }
    });
    // The task runs while the document's owner lives, and is cancelled with it.
    let _running = stored(task);
}

/// One tick at the chosen speed.
fn period() -> Duration {
    Duration::from_secs_f32(1.0 / SETTINGS.speed.max(1.0))
}

/// One block, once the reveal reaches its first token.
fn block_row(block: ReadSignal<tokenize::Block>, cx: Ctx) -> AnyElement {
    let start = block.with_untracked(|block| block.start);
    when(
        move || cx.revealed.get() > start,
        move || block_content(block, cx),
    )
    .into_element()
}

/// A block's content, drawn by what it is.
fn block_content(block: ReadSignal<tokenize::Block>, cx: Ctx) -> AnyElement {
    match block.with_untracked(|block| block.kind.tag()) {
        0 => heading(block, cx),
        1 => paragraph(block, cx),
        2 => list(block, cx),
        3 => code_block(block, cx),
        4 => image_block(block, cx),
        5 => rule(),
        6 => quote(block, cx),
        7 => table(block, cx),
        8 => details(block, cx),
        _ => stack(block, cx),
    }
}

/// A heading, at the size its level takes and with its room above it.
fn heading(block: ReadSignal<tokenize::Block>, cx: Ctx) -> AnyElement {
    let (level, room) = block.with_untracked(|block| match &block.kind {
        BlockKind::Heading { level, room, .. } => (*level, *room),
        _ => (4, 0.0),
    });
    let (size, line, tracking) = heading_metrics(level);
    let tokens = tokens_of(block, |kind| match kind {
        BlockKind::Heading { tokens, .. } => Some(tokens),
        _ => None,
    });
    let cx = cx.with_typo(Typo {
        size,
        line,
        code: false,
        nowrap: false,
        family: tokens::TEXT_FONT,
        color: theme().foreground,
    });

    inline_text(tokens, cx, true)
        .mt(px(room))
        .font_weight(FontWeight::SEMIBOLD)
        .letter_spacing(px(size * tracking))
        .role(AccessibilityRole::Header)
        .into_element()
}

/// A paragraph of prose.
fn paragraph(block: ReadSignal<tokenize::Block>, cx: Ctx) -> AnyElement {
    let tokens = tokens_of(block, |kind| match kind {
        BlockKind::Paragraph { tokens } => Some(tokens),
        _ => None,
    });

    inline_text(tokens, cx, true).select_text().into_element()
}

/// A list: its items, each with its marker and its own blocks.
fn list(block: ReadSignal<tokenize::Block>, cx: Ctx) -> AnyElement {
    let (ordered, start) = block.with_untracked(|block| match &block.kind {
        BlockKind::List { ordered, start, .. } => (*ordered, *start),
        _ => (false, 0),
    });
    let items = computed(move || {
        block.with(|block| match &block.kind {
            BlockKind::List { items, .. } => items.clone(),
            _ => Vec::new(),
        })
    });

    view()
        .w_full()
        .flex_col()
        .gap(px(ITEM_GAP))
        .ps(px(LIST_INDENT))
        .child(each(
            items,
            |item| item.start(),
            move |item, index| list_item(item, index, ordered, start, cx),
        ))
        .into_element()
}

/// One item of a list, with the marker it takes.
fn list_item(
    item: ReadSignal<Item>,
    index: ReadSignal<usize>,
    ordered: bool,
    start: u32,
    cx: Ctx,
) -> AnyElement {
    let at = item.with_untracked(Item::start);
    let checked = item.with_untracked(|item| item.checked);
    let blocks = computed(move || item.with(|item| item.blocks.clone()));

    when(
        move || cx.revealed.get() > at,
        move || {
            view()
                .w_full()
                .flex_row()
                .items_start()
                .gap_2()
                .child(
                    text(move || {
                        SharedString::from(marker(ordered, start, index.get(), checked, cx.depth))
                    })
                    .w(px(MARKER))
                    .text_right()
                    .text_size(px(cx.typo.size))
                    .line_height(LineHeight::Multiple(cx.typo.line))
                    .font_family(cx.typo.family)
                    .text_color(move || theme().muted_foreground),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(blocks_column(blocks, cx.deeper())),
                )
        },
    )
    .into_element()
}

/// What stands beside a list item: its number, its bullet, or a task's mark.
fn marker(ordered: bool, start: u32, index: usize, checked: Option<bool>, depth: u8) -> String {
    if let Some(checked) = checked {
        return if checked { "✓" } else { "•" }.to_owned();
    }
    if ordered {
        return format!("{}.", start as usize + index);
    }

    match depth {
        0 => "•",
        1 => "◦",
        _ => "▪",
    }
    .to_owned()
}

/// A code block: its mono words on the code token's fill, scrolling sideways.
fn code_block(block: ReadSignal<tokenize::Block>, cx: Ctx) -> AnyElement {
    let tokens = tokens_of(block, |kind| match kind {
        BlockKind::Code { tokens } => Some(tokens),
        _ => None,
    });

    scroll()
        .horizontal()
        .scrollbar(false)
        .w_full()
        .rounded(move || theme().radius)
        .border_1()
        .border_color(tokens::code())
        .bg(tokens::code())
        .child(view().flex_none().p_2().child(inline_text(
            tokens,
            cx.with_typo(Typo::code()),
            false,
        )))
        .into_element()
}

/// The image a block of its own shows.
fn image_block(block: ReadSignal<tokenize::Block>, cx: Ctx) -> AnyElement {
    let token = block.with_untracked(|block| match &block.kind {
        BlockKind::Image { token } => Some(token.clone()),
        _ => None,
    });
    let Some(token) = token else {
        return view().into_element();
    };
    let Some(image) = token.image else {
        return view().into_element();
    };

    let mut element = image_element(&image);
    if let Some(entering) = cx.entering(token.index) {
        element = element.bind_motion(&entering);
    }
    if !cx.typo.code {
        element = element.my(px(2.0));
    }

    element.into_element()
}

/// A separator between blocks.
fn rule() -> AnyElement {
    view()
        .w_full()
        .h(px(1.0))
        .bg(move || theme().border)
        .into_element()
}

/// A quotation, its blocks behind a line.
fn quote(block: ReadSignal<tokenize::Block>, cx: Ctx) -> AnyElement {
    let blocks = computed(move || {
        block.with(|block| match &block.kind {
            BlockKind::Quote { blocks } => blocks.clone(),
            _ => Vec::new(),
        })
    });
    let cx = cx.with_typo(Typo {
        color: cx.typo.color.opacity(0.8),
        ..cx.typo
    });

    view()
        .w_full()
        .border_l(px(2.0))
        .border_color(move || theme().border)
        .ps(px(8.0))
        .child(blocks_column(blocks, cx))
        .into_element()
}

/// A disclosure: its summary over its blocks.
fn details(block: ReadSignal<tokenize::Block>, cx: Ctx) -> AnyElement {
    let summary = tokens_of(block, |kind| match kind {
        BlockKind::Details { summary, .. } => Some(summary),
        _ => None,
    });
    let blocks = computed(move || {
        block.with(|block| match &block.kind {
            BlockKind::Details { blocks, .. } => blocks.clone(),
            _ => Vec::new(),
        })
    });

    view()
        .w_full()
        .flex_col()
        .gap(px(BLOCK_GAP))
        .child(inline_text(summary, cx, true).font_weight(FontWeight::SEMIBOLD))
        .child(blocks_column(blocks, cx))
        .into_element()
}

/// A block an extension or the app made, as its own blocks read.
fn stack(block: ReadSignal<tokenize::Block>, cx: Ctx) -> AnyElement {
    let blocks = computed(move || {
        block.with(|block| match &block.kind {
            BlockKind::Stack { blocks } => blocks.clone(),
            _ => Vec::new(),
        })
    });

    blocks_column(blocks, cx).into_element()
}

/// A table: its header over its body, each cell a run of tokens.
fn table(block: ReadSignal<tokenize::Block>, cx: Ctx) -> AnyElement {
    let head = computed(move || {
        block.with(|block| match &block.kind {
            BlockKind::Table { table } => table.head.clone(),
            _ => Vec::new(),
        })
    });
    let rows = computed(move || {
        block.with(|block| match &block.kind {
            BlockKind::Table { table } => table.rows.clone(),
            _ => Vec::new(),
        })
    });
    let cx = cx.with_typo(Typo::table());

    view()
        .w_full()
        .flex_col()
        .gap_1()
        .child(table_row(head, true, cx))
        .child(each(
            move || rows.get().into_iter().enumerate().collect::<Vec<_>>(),
            |(at, _)| *at,
            move |row, _| {
                let cells = computed(move || row.with(|(_, cells)| cells.clone()));

                view()
                    .w_full()
                    .flex_row()
                    .items_start()
                    .gap_3()
                    .child(table_cells(cells, cx))
            },
        ))
        .into_element()
}

/// The header row of a table.
fn table_row(cells: Memo<Vec<Vec<Token>>>, head: bool, cx: Ctx) -> View {
    view()
        .w_full()
        .flex_row()
        .items_start()
        .gap_3()
        .when(head, |row| {
            row.pb(px(4.0))
                .border_b_1()
                .border_color(move || theme().border)
        })
        .child(table_cells(cells, cx))
}

/// The cells of one table row.
fn table_cells(cells: Memo<Vec<Vec<Token>>>, cx: Ctx) -> AnyElement {
    each(
        move || cells.get().into_iter().enumerate().collect::<Vec<_>>(),
        |(at, _)| *at,
        move |cell, _| {
            let tokens = computed(move || cell.with(|(_, tokens)| tokens.clone()));

            view()
                .flex_1()
                .min_w(px(0.0))
                .child(inline_text(tokens, cx, true))
        },
    )
}

/// The blocks of a list item, a quotation or a disclosure.
fn blocks_column(blocks: Memo<Vec<tokenize::Block>>, cx: Ctx) -> View {
    view().w_full().flex_col().gap(px(BLOCK_GAP)).child(each(
        blocks,
        |block| block.key(),
        move |block, _| block_row(block, cx),
    ))
}

/// A block's tokens, read from the block where they stand.
fn tokens_of(
    block: ReadSignal<tokenize::Block>,
    pick: impl Fn(&BlockKind) -> Option<&Vec<Token>> + Copy + 'static,
) -> Memo<Vec<Token>> {
    computed(move || block.with(|block| pick(&block.kind).cloned().unwrap_or_default()))
}

/// `tokens` as one paragraph, with a plain unit for every space and an
/// animated token for every word.
fn inline_text(tokens: Memo<Vec<Token>>, cx: Ctx, full: bool) -> Text {
    let units = computed(move || units_of(&tokens.get(), cx.revealed.get()));
    let typo = cx.typo;
    let mut element = text("");
    if full {
        element = element.w_full();
    }
    element = element
        .text_size(px(typo.size))
        .line_height(LineHeight::Multiple(typo.line))
        .font_family(typo.family)
        .text_color(typo.color);
    if typo.nowrap {
        element = element.whitespace_nowrap();
    }

    element.child(each(
        units,
        |unit| unit.key(),
        move |unit, _| unit_view(unit, cx),
    ))
}

/// One element a paragraph draws: a word, an image, a badge, or the
/// whitespace around one.
#[derive(Clone, Debug, PartialEq)]
struct Unit {
    index: usize,
    part: u8,
    text: SharedString,
    token: Option<Token>,
}

impl Unit {
    fn key(&self) -> (usize, u8) {
        (self.index, self.part)
    }
}

/// The tokens of `tokens` that `revealed` has reached, split into words and
/// the whitespace around them.
fn units_of(tokens: &[Token], revealed: usize) -> Vec<Unit> {
    let mut out = Vec::new();
    for token in tokens.iter().filter(|token| token.index < revealed) {
        let text = token.text.as_str();
        if text.trim().is_empty() {
            if token.kind == Kind::Text {
                if !text.is_empty() {
                    out.push(Unit {
                        index: token.index,
                        part: 0,
                        text: SharedString::from(text.to_owned()),
                        token: None,
                    });
                }
                continue;
            }
            out.push(Unit {
                index: token.index,
                part: 1,
                text: SharedString::default(),
                token: Some(token.clone()),
            });
            continue;
        }

        let start = text.len() - text.trim_start().len();
        let end = text.trim_end().len();
        if start > 0 {
            out.push(Unit {
                index: token.index,
                part: 0,
                text: SharedString::from(text[..start].to_owned()),
                token: None,
            });
        }
        let body: SharedString = SharedString::from(text[start..end].to_owned());
        out.push(Unit {
            index: token.index,
            part: 1,
            text: body.clone(),
            token: Some(Token {
                text: body,
                ..token.clone()
            }),
        });
        if end < text.len() {
            out.push(Unit {
                index: token.index,
                part: 2,
                text: SharedString::from(text[end..].to_owned()),
                token: None,
            });
        }
    }
    out
}

/// One unit: whitespace as plain text, a token with its entrance.
fn unit_view(unit: ReadSignal<Unit>, cx: Ctx) -> AnyElement {
    let typo = cx.typo;
    if unit.with_untracked(|unit| unit.token.is_none()) {
        let mut element = text(move || unit.with(|unit| unit.text.clone()))
            .text_size(px(typo.size))
            .line_height(LineHeight::Multiple(typo.line))
            .font_family(typo.family)
            .text_color(typo.color);
        if typo.nowrap {
            element = element.whitespace_nowrap();
        }

        return element.into_element();
    }

    let Some(token) = unit.with_untracked(|unit| unit.token.clone()) else {
        return text("").into_element();
    };

    match token.kind {
        Kind::Break => text("\n").into_element(),
        Kind::Image => {
            let Some(image) = token.image else {
                return text("").into_element();
            };
            let mut element = image_element(&image).h(px(typo.size)).rounded(px(2.0));
            if let Some(entering) = cx.entering(token.index) {
                element = element.bind_motion(&entering);
            }

            element.into_element()
        }
        Kind::Badge => badge(&token, unit, cx),
        Kind::Text => {
            if SETTINGS.separator == Separator::Char && !token.atomic {
                chars(&token, unit, cx)
            } else {
                word(&token, unit, cx)
            }
        }
    }
}

/// One word, drawn with its marks and its entrance.
fn word(token: &Token, unit: ReadSignal<Unit>, cx: Ctx) -> AnyElement {
    let style = &token.style;
    let typo = cx.typo;
    let size = if style.code { CODE_SIZE } else { typo.size };
    let family = if style.code || style.code_block {
        code::MONO_FONT
    } else {
        typo.family
    };
    let mut element = view();
    if let Some(entering) = cx.entering(token.index) {
        element = element.bind_motion(&entering);
    }
    element = decorated(element, style);
    element = element.font_family(family);

    let mut span = text(move || unit.with(|unit| unit.text.clone()))
        .text_size(px(size))
        .line_height(LineHeight::Multiple(typo.line))
        .font_family(family);
    span = marked(span, style, typo);

    element.child(span).into_element()
}

/// One word in character mode: every character an entrance of its own, so a
/// word that grows keeps the silky arrival.
fn chars(token: &Token, unit: ReadSignal<Unit>, cx: Ctx) -> AnyElement {
    let style = &token.style;
    let typo = cx.typo;
    let size = if style.code { CODE_SIZE } else { typo.size };
    let family = if style.code || style.code_block {
        code::MONO_FONT
    } else {
        typo.family
    };
    let mut element = view();
    if let Some(entering) = cx.entering(token.index) {
        element = element.bind_motion(&entering);
    }
    element = decorated(element, style);
    element = element.font_family(family);

    let mut inner = text("")
        .text_size(px(size))
        .line_height(LineHeight::Multiple(typo.line))
        .font_family(family);
    inner = marked(inner, style, typo);
    let text_of = unit.with_untracked(|unit| unit.text.to_string());
    for character in text_of.chars() {
        let glyph = text(SharedString::from(character.to_string()))
            .text_size(px(size))
            .line_height(LineHeight::Multiple(typo.line))
            .font_family(family);
        let mut character = view().child(glyph);
        character = character.font_family(family);
        if let Some(entering) = cx.entering(token.index) {
            character = character.bind_motion(&entering);
        }
        inner = inner.child(character);
    }

    element.child(inner).into_element()
}

/// An inline badge an `<ap … />` node makes.
fn badge(token: &Token, unit: ReadSignal<Unit>, cx: Ctx) -> AnyElement {
    let Some(badge) = token.badge.clone() else {
        return word(token, unit, cx);
    };
    let mut element = view().px(px(6.0)).rounded_full().bg(move || theme().muted);
    if let Some(entering) = cx.entering(token.index) {
        element = element.bind_motion(&entering);
    }
    if let Some(url) = badge.url.clone() {
        element = element.role(AccessibilityRole::Link).on_press(move || {
            drop(open_url(url.to_string()));
        });
    }

    element
        .child(
            text(badge.label.clone())
                .font_family(cx.typo.family)
                .text_xs()
                .text_color(tokens::meta),
        )
        .into_element()
}

/// The wrapper's own marks: a code chip's fill, a link's press.
fn decorated(mut element: View, style: &Style) -> View {
    if style.code {
        element = element
            .bg(move || theme().muted)
            .rounded(px(4.0))
            .px(px(3.0))
            .py(px(1.0));
    }
    if style.highlight || SETTINGS.animation == Animation::Highlight {
        element = element.bg(highlight());
    }
    if let Some(link) = style.link.clone() {
        element = element.role(AccessibilityRole::Link).on_press(move || {
            drop(open_url(link.to_string()));
        });
    }

    element
}

/// A text's marks: weight, slant and color; a link takes the theme's ink.
fn marked(mut element: Text, style: &Style, typo: Typo) -> Text {
    let family = if style.code || style.code_block {
        code::MONO_FONT
    } else {
        typo.family
    };
    element = element.font_family(family);
    if style.bold {
        element = element.font_weight(FontWeight::SEMIBOLD);
    }
    if style.italic || style.ink.is_some_and(|ink| ink.italic()) {
        element = element.italic();
    }
    if style.strike {
        element = element.line_through();
    }
    if style.underline || style.link.is_some() {
        element = element.underline();
    }
    if style.link.is_some() {
        element = element.text_color(link_color());
    } else if let Some(ink) = style.ink {
        element = element.text_color(ink.color());
    } else if SETTINGS.animation == Animation::ColorTransition {
        element = element.text_color(move || theme().destructive);
    } else {
        element = element.text_color(typo.color);
    }
    if typo.nowrap {
        element = element.whitespace_nowrap();
    }

    element
}

/// An image at the size its own attributes give it.
fn image_element(picture: &Picture) -> ImageElement {
    let mut element = image(picture.src.clone())
        .label(picture.alt.clone())
        .max_w(relative(1.0));
    if let Some(width) = picture.width {
        element = element.w(px(width));
    }
    if let Some(height) = picture.height {
        element = element.h(px(height));
    }

    element
}

/// A heading level's size, line height and letter spacing.
fn heading_metrics(level: u8) -> (f32, f32, f32) {
    match level {
        1 => (27.0, 1.3, -0.02),
        2 => (20.0, 1.35, -0.012),
        3 => (17.0, 1.35, -0.012),
        _ => (15.0, 1.35, -0.012),
    }
}

/// The theme's link ink.
fn link_color() -> AdaptiveColor {
    theme().color("link").unwrap_or_else(|| theme().ring)
}

/// The theme's highlight fill.
fn highlight() -> AdaptiveColor {
    theme()
        .color("highlight")
        .unwrap_or_else(|| theme().primary)
}

/// The entrance the settings choose, if they choose one.
fn enter_spec() -> Option<MotionSpec> {
    let duration = SETTINGS.duration * 1000.0;
    if duration <= 0.0 {
        return None;
    }
    let timing = KeyframeTiming::new(duration).easing(SETTINGS.timing.easing());

    let spec = match SETTINGS.animation {
        Animation::None | Animation::Highlight | Animation::ColorTransition => return None,
        Animation::FadeIn | Animation::BlurIn | Animation::BlurAndSharpen => {
            MotionSpec::new(timing).values(MotionChannel::Opacity, [0.0, 1.0])
        }
        Animation::DropIn => MotionSpec::new(timing)
            .values(MotionChannel::Opacity, [0.0, 1.0])
            .values(MotionChannel::TranslateY, [-4.0, 0.0]),
        Animation::SlideUp => MotionSpec::new(timing)
            .values(MotionChannel::Opacity, [0.0, 1.0])
            .values(MotionChannel::TranslateY, [4.0, 0.0]),
        Animation::FadeAndScale => MotionSpec::new(timing)
            .values(MotionChannel::Opacity, [0.0, 1.0])
            .values(MotionChannel::Scale, [0.5, 1.0]),
        Animation::BounceIn => MotionSpec::new(timing).track(
            MotionChannel::TranslateY,
            [
                Keyframe::at(0.0, 0.0),
                Keyframe::at(0.2, -4.0),
                Keyframe::at(0.4, 0.0),
                Keyframe::at(0.6, -2.0),
                Keyframe::at(0.8, 0.0),
                Keyframe::at(1.0, 0.0),
            ],
        ),
        Animation::Elastic => MotionSpec::new(timing).track(
            MotionChannel::Scale,
            [
                Keyframe::at(0.0, 1.0),
                Keyframe::at(0.1, 1.2),
                Keyframe::at(1.0, 1.0),
            ],
        ),
        Animation::Wave => MotionSpec::new(timing).track(
            MotionChannel::TranslateY,
            [
                Keyframe::at(0.0, 0.0),
                Keyframe::at(0.5, -4.0),
                Keyframe::at(1.0, 0.0),
            ],
        ),
        Animation::SlideInFromLeft => MotionSpec::new(timing)
            .values(MotionChannel::Opacity, [0.0, 1.0])
            .values(MotionChannel::TranslateX, [-16.0, 0.0]),
        Animation::RotateIn => MotionSpec::new(timing)
            .values(MotionChannel::Opacity, [0.0, 1.0])
            .values(MotionChannel::Rotate, [-360.0, 0.0]),
        Animation::Pulse => MotionSpec::new(timing).values(MotionChannel::Opacity, [1.0, 0.5, 1.0]),
    };

    Some(spec)
}
