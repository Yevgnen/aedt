//! Markdown and text read into the tokens the stream reveals: whole words,
//! images and badges, each carrying the marks it was written with and the
//! place it takes in the document.

use nsh_base::text_view::{
    Block as MdBlock, CustomNode, Document, Image as MdImage, ImageLength, Inline,
    ListItem as MdListItem, MarkdownOptions, TextView,
};
use nsh_core::prelude::*;

use super::BLOCK_GAP;
use crate::highlight;

/// How one token is drawn: its inline marks, its link if it has one, and the
/// syntax ink a code block's language gives it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub underline: bool,
    pub code: bool,
    pub code_block: bool,
    pub highlight: bool,
    pub link: Option<SharedString>,
    pub ink: Option<highlight::Token>,
}

/// What a token is: words, an image, an inline badge or a line break.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Image,
    Badge,
    Break,
}

/// An image a token shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub src: SharedString,
    pub alt: SharedString,
    pub width: Option<f32>,
    pub height: Option<f32>,
}

/// A badge an inline custom node makes (`<ap … />`).
#[derive(Clone, Debug, PartialEq)]
pub struct Badge {
    pub label: SharedString,
    pub url: Option<SharedString>,
}

/// The smallest piece the stream reveals and animates.
#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub index: usize,
    pub text: SharedString,
    pub style: Style,
    pub kind: Kind,
    /// Kept whole in character mode: code, an image, a badge or a line break.
    pub atomic: bool,
    pub image: Option<Picture>,
    pub badge: Option<Badge>,
}

/// A document flattened into blocks of tokens.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Doc {
    pub blocks: Vec<Block>,
    /// How many tokens the whole document holds.
    pub count: usize,
}

/// One block, and where its first token stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub start: usize,
    pub kind: BlockKind,
}

impl Block {
    /// Its identity among its siblings: where it starts and what it is.
    pub fn key(&self) -> (usize, u8) {
        (self.start, self.kind.tag())
    }
}

/// What a block is.
#[derive(Clone, Debug, PartialEq)]
pub enum BlockKind {
    Heading {
        level: u8,
        room: f32,
        tokens: Vec<Token>,
    },
    Paragraph {
        tokens: Vec<Token>,
    },
    List {
        ordered: bool,
        start: u32,
        items: Vec<Item>,
    },
    Code {
        tokens: Vec<Token>,
    },
    Image {
        token: Token,
    },
    Rule,
    Quote {
        blocks: Vec<Block>,
    },
    Table {
        table: Table,
    },
    Details {
        summary: Vec<Token>,
        blocks: Vec<Block>,
    },
    Stack {
        blocks: Vec<Block>,
    },
}

impl BlockKind {
    /// Its kind as one byte, for the row key.
    pub fn tag(&self) -> u8 {
        match self {
            Self::Heading { .. } => 0,
            Self::Paragraph { .. } => 1,
            Self::List { .. } => 2,
            Self::Code { .. } => 3,
            Self::Image { .. } => 4,
            Self::Rule => 5,
            Self::Quote { .. } => 6,
            Self::Table { .. } => 7,
            Self::Details { .. } => 8,
            Self::Stack { .. } => 9,
        }
    }
}

/// One item of a list, with its own blocks.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub checked: Option<bool>,
    pub blocks: Vec<Block>,
}

impl Item {
    /// Where the item starts: its first block's first token.
    pub fn start(&self) -> usize {
        self.blocks.first().map_or(0, |block| block.start)
    }
}

/// A table: its header and body cells, each a run of tokens.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub head: Vec<Vec<Token>>,
    pub rows: Vec<Vec<Vec<Token>>>,
}

/// Markdown `source` read into the stream's blocks. `streaming` says whether
/// it is still arriving: the parser then shows its open syntax as closed.
pub fn markdown(source: &str, streaming: bool) -> Doc {
    let document = TextView::parse(
        source.to_owned(),
        Some(MarkdownOptions {
            streaming,
            ..MarkdownOptions::default()
        }),
        None,
    );

    Builder::default().document(&document)
}

/// `text` read into one paragraph of whole words.
pub fn plain(text: &str) -> Doc {
    let mut builder = Builder::default();
    let tokens = builder.text_tokens(text, Style::default());

    builder.doc(tokens)
}

/// `code` read into one code block of whole words, in `language` when the
/// highlighter knows it.
pub fn code(code: &str, language: Option<&str>) -> Doc {
    let mut builder = Builder::default();
    let style = Style {
        code_block: true,
        ..Style::default()
    };
    let tokens = builder.code_tokens(code, language, style);
    let count = builder.next;
    if tokens.is_empty() {
        return Doc {
            blocks: Vec::new(),
            count,
        };
    }
    let start = tokens[0].index;

    Doc {
        blocks: vec![Block {
            start,
            kind: BlockKind::Code { tokens },
        }],
        count,
    }
}

/// What comes before a block, for a heading's room above it.
#[derive(Clone, Copy, Default)]
enum Before {
    #[default]
    Nothing,
    Heading,
    Block,
}

/// A heading level's typography.
struct Heading {
    size: f32,
    above: f32,
}

/// The typography of a heading `level`.
fn heading(level: u8) -> Heading {
    match level {
        1 => Heading {
            size: 27.0,
            above: 1.1,
        },
        2 => Heading {
            size: 20.0,
            above: 1.6,
        },
        3 => Heading {
            size: 17.0,
            above: 1.4,
        },
        _ => Heading {
            size: 15.0,
            above: 1.4,
        },
    }
}

/// The room a heading of `level` keeps above it after `before`.
fn room(level: u8, before: Before) -> f32 {
    let heading = heading(level);
    let above = match before {
        Before::Nothing => return 0.0,
        Before::Heading => 0.6,
        Before::Block => heading.above,
    };

    (heading.size * above - BLOCK_GAP).max(0.0)
}

#[derive(Default)]
struct Builder {
    next: usize,
    pending: String,
}

impl Builder {
    /// The blocks of `document`, in reading order.
    fn document(mut self, document: &Document) -> Doc {
        let blocks = self.blocks(&document.blocks);

        Doc {
            blocks,
            count: self.next,
        }
    }

    /// `tokens` as one paragraph, or no block at all when they are empty.
    fn doc(self, tokens: Vec<Token>) -> Doc {
        let count = self.next;
        if tokens.is_empty() {
            return Doc {
                blocks: Vec::new(),
                count,
            };
        }
        let start = tokens[0].index;

        Doc {
            blocks: vec![Block {
                start,
                kind: BlockKind::Paragraph { tokens },
            }],
            count,
        }
    }

    /// The blocks of `blocks`, each with the one before it known for a
    /// heading's room.
    fn blocks(&mut self, blocks: &[MdBlock]) -> Vec<Block> {
        let mut out = Vec::new();
        let mut before = Before::Nothing;
        for block in blocks {
            if let Some(block) = self.block(block, before) {
                before = match block.kind {
                    BlockKind::Heading { .. } => Before::Heading,
                    _ => Before::Block,
                };
                out.push(block);
            }
        }
        out
    }

    /// One block, or nothing when it holds no token to reveal.
    fn block(&mut self, block: &MdBlock, before: Before) -> Option<Block> {
        match block {
            MdBlock::Heading { level, content, .. } => {
                let tokens = self.inline_tokens(content, Style::default());
                if tokens.is_empty() {
                    return None;
                }
                let start = tokens[0].index;

                Some(Block {
                    start,
                    kind: BlockKind::Heading {
                        level: *level,
                        room: room(*level, before),
                        tokens,
                    },
                })
            }
            MdBlock::Paragraph { content } => {
                let tokens = self.inline_tokens(content, Style::default());
                match tokens.as_slice() {
                    [] => None,
                    [token] if token.kind == Kind::Image => Some(Block {
                        start: token.index,
                        kind: BlockKind::Image {
                            token: token.clone(),
                        },
                    }),
                    _ => {
                        let start = tokens[0].index;

                        Some(Block {
                            start,
                            kind: BlockKind::Paragraph { tokens },
                        })
                    }
                }
            }
            MdBlock::List {
                ordered,
                start,
                items,
                ..
            } => {
                let mut parsed = Vec::new();
                for item in items {
                    let item = self.item(item);
                    if !item.blocks.is_empty() {
                        parsed.push(item);
                    }
                }
                if parsed.is_empty() {
                    return None;
                }
                let at = parsed[0].start();

                Some(Block {
                    start: at,
                    kind: BlockKind::List {
                        ordered: *ordered,
                        start: *start,
                        items: parsed,
                    },
                })
            }
            MdBlock::CodeBlock(code) => {
                let style = Style {
                    code_block: true,
                    ..Style::default()
                };
                let tokens = self.code_tokens(&code.code, code.language.as_deref(), style);
                if tokens.is_empty() {
                    return None;
                }
                let start = tokens[0].index;

                Some(Block {
                    start,
                    kind: BlockKind::Code { tokens },
                })
            }
            MdBlock::Math { tex } => {
                let style = Style {
                    code_block: true,
                    ..Style::default()
                };
                let tokens = self.text_tokens(tex, style);
                if tokens.is_empty() {
                    return None;
                }
                let start = tokens[0].index;

                Some(Block {
                    start,
                    kind: BlockKind::Code { tokens },
                })
            }
            MdBlock::Rule => {
                let start = self.next;
                self.next += 1;

                Some(Block {
                    start,
                    kind: BlockKind::Rule,
                })
            }
            MdBlock::Blockquote { children, .. } => {
                let blocks = self.blocks(children);
                if blocks.is_empty() {
                    return None;
                }
                let start = blocks[0].start;

                Some(Block {
                    start,
                    kind: BlockKind::Quote { blocks },
                })
            }
            MdBlock::Table(table) => {
                let start = self.next;
                let mut head = Vec::new();
                for cell in &table.head {
                    head.push(self.inline_tokens(&cell.content, Style::default()));
                }
                let mut rows = Vec::new();
                for row in &table.rows {
                    let mut cells = Vec::new();
                    for cell in row {
                        cells.push(self.inline_tokens(&cell.content, Style::default()));
                    }
                    rows.push(cells);
                }
                if head.is_empty() && rows.is_empty() {
                    return None;
                }

                Some(Block {
                    start,
                    kind: BlockKind::Table {
                        table: Table { head, rows },
                    },
                })
            }
            MdBlock::Details {
                summary, children, ..
            } => {
                let style = Style {
                    bold: true,
                    ..Style::default()
                };
                let summary = self.inline_tokens(summary, style);
                let blocks = self.blocks(children);
                let start = summary.first().map_or_else(
                    || blocks.first().map_or(self.next, |block| block.start),
                    |token| token.index,
                );

                Some(Block {
                    start,
                    kind: BlockKind::Details { summary, blocks },
                })
            }
            MdBlock::Custom(node) => self.custom(node),
            _ => None,
        }
    }

    /// One item of a list, its own blocks read as they came.
    fn item(&mut self, item: &MdListItem) -> Item {
        Item {
            checked: item.checked,
            blocks: self.blocks(&item.children),
        }
    }

    /// A block an extension or the app made, as its content reads.
    fn custom(&mut self, node: &CustomNode) -> Option<Block> {
        if !node.children.is_empty() {
            let blocks = self.blocks(&node.children);
            if blocks.is_empty() {
                return None;
            }
            let start = blocks[0].start;

            return Some(Block {
                start,
                kind: BlockKind::Stack { blocks },
            });
        }
        if !node.content.is_empty() {
            let tokens = self.inline_tokens(&node.content, Style::default());
            if tokens.is_empty() {
                return None;
            }
            let start = tokens[0].index;

            return Some(Block {
                start,
                kind: BlockKind::Paragraph { tokens },
            });
        }
        if node.text.is_empty() {
            return None;
        }
        let tokens = self.text_tokens(&node.text, Style::default());
        if tokens.is_empty() {
            return None;
        }
        let start = tokens[0].index;

        Some(Block {
            start,
            kind: BlockKind::Paragraph { tokens },
        })
    }

    /// `nodes` read into one run of tokens.
    fn inline_tokens(&mut self, nodes: &[Inline], style: Style) -> Vec<Token> {
        self.pending.clear();
        let mut out = Vec::new();
        self.flatten(nodes, &style, &mut out);
        self.flush_pending(&mut out, style);
        out
    }

    /// `text` read into one run of tokens.
    fn text_tokens(&mut self, text: &str, style: Style) -> Vec<Token> {
        self.pending.clear();
        let mut out = Vec::new();
        self.push_text(&mut out, text, style.clone());
        self.flush_pending(&mut out, style);
        out
    }

    /// `code` read in `language` when the highlighter knows it: each line's
    /// tokens take the ink of the range they fall in, and its newline follows
    /// them. A language, or a line, the highlighter leaves plain reads as
    /// [`Self::text_tokens`] gives it.
    fn code_tokens(&mut self, code: &str, language: Option<&str>, style: Style) -> Vec<Token> {
        let Some(language) = language else {
            return self.text_tokens(code, style);
        };
        let lines: Vec<&str> = code.lines().collect();
        let inks = highlight::spans_in(language, &lines);
        if inks.iter().all(Vec::is_empty) {
            return self.text_tokens(code, style);
        }

        self.pending.clear();
        let mut out = Vec::new();
        for (at, (line, inks)) in lines.iter().zip(inks).enumerate() {
            let mut cursor = 0;
            for (start, end, ink) in inks {
                if start > cursor
                    && let Some(text) = line.get(cursor..start)
                {
                    self.push_text(&mut out, text, style.clone());
                }
                if end > start
                    && let Some(text) = line.get(start..end)
                {
                    self.push_text(
                        &mut out,
                        text,
                        Style {
                            ink: Some(ink),
                            ..style.clone()
                        },
                    );
                }
                cursor = cursor.max(end);
            }
            if cursor < line.len()
                && let Some(text) = line.get(cursor..)
            {
                self.push_text(&mut out, text, style.clone());
            }
            if at + 1 < lines.len() {
                self.pending.push('\n');
            }
        }
        self.flush_pending(&mut out, style);
        out
    }

    /// The tokens of `nodes`, each in the marks `style` carries.
    fn flatten(&mut self, nodes: &[Inline], style: &Style, out: &mut Vec<Token>) {
        for node in nodes {
            match node {
                Inline::Text { text } => self.push_text(out, text, style.clone()),
                Inline::Strong { content } => self.flatten(
                    content,
                    &Style {
                        bold: true,
                        ..style.clone()
                    },
                    out,
                ),
                Inline::Emphasis { content } => self.flatten(
                    content,
                    &Style {
                        italic: true,
                        ..style.clone()
                    },
                    out,
                ),
                Inline::Strikethrough { content } => self.flatten(
                    content,
                    &Style {
                        strike: true,
                        ..style.clone()
                    },
                    out,
                ),
                Inline::Underline { content } => self.flatten(
                    content,
                    &Style {
                        underline: true,
                        ..style.clone()
                    },
                    out,
                ),
                Inline::Highlight { content, .. } => self.flatten(
                    content,
                    &Style {
                        highlight: true,
                        ..style.clone()
                    },
                    out,
                ),
                Inline::TextStyle { content, .. }
                | Inline::Superscript { content }
                | Inline::Subscript { content }
                | Inline::Small { content } => self.flatten(content, style, out),
                Inline::Code { code } => self.push_atomic(
                    out,
                    code,
                    Style {
                        code: true,
                        ..style.clone()
                    },
                    Kind::Text,
                    None,
                    None,
                ),
                Inline::Keyboard { text } => self.push_atomic(
                    out,
                    text,
                    Style {
                        code: true,
                        ..style.clone()
                    },
                    Kind::Text,
                    None,
                    None,
                ),
                Inline::Link { url, content, .. } => self.flatten(
                    content,
                    &Style {
                        link: Some(SharedString::from(url.clone())),
                        ..style.clone()
                    },
                    out,
                ),
                Inline::Image(image) => self.push_atomic(
                    out,
                    "",
                    style.clone(),
                    Kind::Image,
                    Some(image_data(image)),
                    None,
                ),
                Inline::Math { tex } => self.push_atomic(
                    out,
                    tex,
                    Style {
                        code: true,
                        ..style.clone()
                    },
                    Kind::Text,
                    None,
                    None,
                ),
                Inline::Break => {
                    self.push_atomic(out, "\n", style.clone(), Kind::Break, None, None)
                }
                Inline::FootnoteReference { index, .. } => self.push_atomic(
                    out,
                    &format!("[{index}]"),
                    style.clone(),
                    Kind::Text,
                    None,
                    None,
                ),
                Inline::Custom(node) => {
                    let label = node
                        .attributes
                        .get("triggertext")
                        .or_else(|| node.attributes.get("triggerText"))
                        .cloned()
                        .unwrap_or_else(|| node.text.clone());
                    let url = node.attributes.get("link").cloned();
                    self.push_atomic(
                        out,
                        "",
                        style.clone(),
                        Kind::Badge,
                        None,
                        Some(Badge {
                            label: label.into(),
                            url: url.map(SharedString::from),
                        }),
                    );
                }
                _ => {}
            }
        }
    }

    /// Splits `text` into whole words, each carrying the whitespace around it.
    fn push_text(&mut self, out: &mut Vec<Token>, text: &str, style: Style) {
        for chunk in words(text) {
            if chunk.chars().all(char::is_whitespace) {
                self.pending.push_str(chunk);
                continue;
            }

            let mut body = std::mem::take(&mut self.pending);
            body.push_str(chunk);
            let index = self.next;
            self.next += 1;
            out.push(Token {
                index,
                text: body.into(),
                atomic: style.code,
                style: style.clone(),
                kind: Kind::Text,
                image: None,
                badge: None,
            });
        }
    }

    /// `body` as one token, with the whitespace before it.
    fn push_atomic(
        &mut self,
        out: &mut Vec<Token>,
        body: &str,
        style: Style,
        kind: Kind,
        image: Option<Picture>,
        badge: Option<Badge>,
    ) {
        let mut text = std::mem::take(&mut self.pending);
        text.push_str(body);
        let index = self.next;
        self.next += 1;
        out.push(Token {
            index,
            text: text.into(),
            atomic: kind != Kind::Text || style.code,
            style,
            kind,
            image,
            badge,
        });
    }

    /// Leaves whitespace that ends a block on its last token.
    fn flush_pending(&mut self, out: &mut Vec<Token>, style: Style) {
        if self.pending.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut self.pending);
        if let Some(last) = out.last_mut() {
            let mut text = last.text.to_string();
            text.push_str(&pending);
            last.text = text.into();
        } else {
            let index = self.next;
            self.next += 1;
            out.push(Token {
                index,
                text: pending.into(),
                atomic: style.code,
                style,
                kind: Kind::Text,
                image: None,
                badge: None,
            });
        }
    }
}

/// `text` split into whole words, each with the whitespace before and after
/// it, and whitespace-only runs of their own. A run with no spaces in it —
/// Chinese, Japanese, Korean — is split by character, since that is the unit
/// those scripts read a word at a time.
fn words(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let start = at;
        while let Some(character) = text[at..].chars().next() {
            if !character.is_whitespace() {
                break;
            }
            at += character.len_utf8();
        }
        let Some(first) = text[at..].chars().next() else {
            out.push(&text[start..]);
            break;
        };
        if is_cjk(first) {
            at += first.len_utf8();
        } else {
            while let Some(character) = text[at..].chars().next() {
                if character.is_whitespace() || is_cjk(character) {
                    break;
                }
                at += character.len_utf8();
            }
        }
        while let Some(character) = text[at..].chars().next() {
            if !character.is_whitespace() {
                break;
            }
            at += character.len_utf8();
        }
        out.push(&text[start..at]);
    }
    out
}

/// Whether `character` is one of the scripts that read without spaces between
/// words: Han, kana, Hangul, and their punctuation.
fn is_cjk(character: char) -> bool {
    matches!(
        character as u32,
        0x3000..=0x303F
            | 0x3040..=0x30FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xAC00..=0xD7AF
            | 0xF900..=0xFAFF
            | 0xFF00..=0xFFEF
    )
}

/// The image `image` shows, at the size its own attributes give it.
fn image_data(image: &MdImage) -> Picture {
    let points = |length: Option<ImageLength>| match length {
        Some(ImageLength::Points(points)) => Some(points.0),
        _ => None,
    };

    Picture {
        src: SharedString::from(image.src.clone()),
        alt: SharedString::from(image.alt.clone()),
        width: points(image.width),
        height: points(image.height),
    }
}
