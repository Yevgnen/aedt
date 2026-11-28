//! Syntax colours for a diff's lines: the language is the file's, and the inks
//! are the ones a reply's code blocks take, so the two read alike.

use std::sync::OnceLock;

use nsh_core::prelude::*;
use syntect::parsing::{ParseState, ScopeStack, SyntaxReference, SyntaxSet};

/// A kind of token, by what it means rather than by the grammar that made it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Token {
    Comment,
    Keyword,
    String,
    Number,
    Title,
    Attr,
    Built,
}

impl Token {
    /// Its ink: the light and dark pair a code block's highlighter uses.
    pub fn color(self) -> AdaptiveColor {
        match self {
            Self::Comment => AdaptiveColor::rgb(0x6e7781, 0x7d7a72),
            Self::Keyword => AdaptiveColor::rgb(0x8250df, 0xc4a7ff),
            Self::String => AdaptiveColor::rgb(0x116329, 0x9fd68a),
            Self::Number => AdaptiveColor::rgb(0x953800, 0xf5b27a),
            Self::Title => AdaptiveColor::rgb(0x0550ae, 0x82b8ff),
            Self::Attr => AdaptiveColor::rgb(0x7d4e00, 0xf0c674),
            Self::Built => AdaptiveColor::rgb(0x0a7285, 0x6fd3d8),
        }
    }

    /// Whether it is set in italics.
    pub fn italic(self) -> bool {
        self == Self::Comment
    }
}

/// The tokens of `lines` in the language `path` names: for each line, the byte
/// ranges that take a token's ink. A file whose language is unknown has none,
/// and reads plain.
pub fn spans(path: &str, lines: &[&str]) -> Vec<Vec<(usize, usize, Token)>> {
    let Some(syntax) = syntax_of(path) else {
        return vec![Vec::new(); lines.len()];
    };

    spans_with(syntax, lines)
}

/// The tokens of `lines` in `language`, the info string a Markdown fence
/// carries (`python`, `ts`, `json`): for each line, the byte ranges that take a
/// token's ink. A language the set does not know has none, and reads plain.
pub fn spans_in(language: &str, lines: &[&str]) -> Vec<Vec<(usize, usize, Token)>> {
    let Some(syntax) = syntax_of_language(language) else {
        return vec![Vec::new(); lines.len()];
    };

    spans_with(syntax, lines)
}

/// The tokens of `lines` in `syntax`, each line parsed after the lines before
/// it.
fn spans_with(syntax: &SyntaxReference, lines: &[&str]) -> Vec<Vec<(usize, usize, Token)>> {
    let mut state = ParseState::new(syntax);
    let mut stack = ScopeStack::new();

    lines
        .iter()
        .map(|line| line_spans(&mut state, &mut stack, line))
        .collect()
}

/// The syntax a Markdown fence's `language` names, by its token, extension or
/// name; a short fence name (`py`, `ts`, `js`) resolves to the full one.
fn syntax_of_language(language: &str) -> Option<&'static SyntaxReference> {
    let syntaxes = syntaxes();

    syntaxes
        .find_syntax_by_token(language)
        .or_else(|| syntaxes.find_syntax_by_extension(language))
        .or_else(|| syntaxes.find_syntax_by_name(language))
        .or_else(|| {
            let name = match language.to_ascii_lowercase().as_str() {
                "python" | "py" => "Python",
                "javascript" | "js" => "JavaScript",
                "jsx" => "JavaScript (Babel)",
                "typescript" | "ts" => "TypeScript",
                "tsx" => "TypescriptReact",
                "bash" | "sh" | "shell" | "zsh" => "Bash",
                "rust" | "rs" => "Rust",
                "yaml" | "yml" => "YAML",
                "markdown" | "md" => "Markdown",
                "csharp" | "cs" => "C#",
                "c++" | "cpp" => "C++",
                "json" => "JSON",
                "html" => "HTML",
                "css" => "CSS",
                "go" => "Go",
                "java" => "Java",
                "kotlin" => "Kotlin",
                "lua" => "Lua",
                "php" => "PHP",
                "ruby" | "rb" => "Ruby",
                "sql" => "SQL",
                "swift" => "Swift",
                "toml" => "TOML",
                "xml" => "XML",
                _ => return None,
            };

            syntaxes.find_syntax_by_name(name)
        })
}

/// The tokens of one line, parsed after the lines before it.
fn line_spans(
    state: &mut ParseState,
    stack: &mut ScopeStack,
    line: &str,
) -> Vec<(usize, usize, Token)> {
    let mut spans = Vec::new();
    // The syntax set matches its end-of-line rules at a newline: without one,
    // a line comment stays open into the line after it.
    let mut padded = String::with_capacity(line.len() + 1);
    padded.push_str(line);
    padded.push('\n');
    let Ok(ops) = state.parse_line(&padded, syntaxes()) else {
        return spans;
    };
    let limit = line.len();

    let mut at = 0;
    for (offset, op) in ops {
        let end = offset.min(limit);
        if end > at
            && let Some(token) = token_of(stack)
        {
            spans.push((at, end, token));
        }
        if stack.apply(&op).is_err() {
            break;
        }
        at = end;
    }
    if at < limit
        && let Some(token) = token_of(stack)
    {
        spans.push((at, limit, token));
    }

    spans
}

/// The token a scope stack ends in: its most specific scope that names one.
fn token_of(stack: &ScopeStack) -> Option<Token> {
    stack
        .as_slice()
        .iter()
        .rev()
        .find_map(|scope| token_named(&scope.build_string()))
}

/// The token a scope names, by the prefixes grammars share.
fn token_named(scope: &str) -> Option<Token> {
    Some(if scope.starts_with("comment") {
        Token::Comment
    } else if scope.starts_with("keyword") || scope.starts_with("storage") {
        Token::Keyword
    } else if scope.starts_with("string") {
        Token::String
    } else if scope.starts_with("constant") {
        Token::Number
    } else if scope.starts_with("entity.name.function")
        || scope.starts_with("entity.name.type")
        || scope.starts_with("entity.name.class")
        || scope.starts_with("entity.name.tag")
    {
        Token::Title
    } else if scope.starts_with("variable.parameter")
        || scope.starts_with("entity.other.attribute-name")
        || scope.starts_with("variable.other.member")
        || scope.starts_with("variable.other.property")
    {
        Token::Attr
    } else if scope.starts_with("support") {
        Token::Built
    } else {
        return None;
    })
}

/// The syntax set every lookup shares, loaded once.
fn syntaxes() -> &'static SyntaxSet {
    static SYNTAXES: OnceLock<SyntaxSet> = OnceLock::new();
    SYNTAXES.get_or_init(two_face::syntax::extra_newlines)
}

/// The syntax `path` names by its extension, when the set has one.
fn syntax_of(path: &str) -> Option<&'static SyntaxReference> {
    let (_, extension) = path.rsplit_once('.')?;
    syntaxes().find_syntax_by_extension(extension)
}
