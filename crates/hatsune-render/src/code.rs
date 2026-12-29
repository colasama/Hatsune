//! Tree-sitter syntax highlighting for fenced code blocks.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use tree_sitter_highlight::{HighlightConfiguration, HighlightEvent, Highlighter};

/// Canonical highlight token names matching our theme `SyntaxColors`.
pub const HIGHLIGHT_NAMES: &[&str] = &[
    "keyword",
    "string",
    "comment",
    "function",
    "type",
    "number",
    "operator",
    "variable",
    "attribute",
    "punctuation",
];

/// Semantic syntax token category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyntaxToken {
    /// Language keyword (`fn`, `if`, `return`, ...).
    Keyword,
    /// String or char literal.
    String,
    /// Line or block comment.
    Comment,
    /// Function or method name.
    Function,
    /// Type, struct, class, or enum name.
    Type,
    /// Numeric or boolean constant.
    Number,
    /// Operator (`+`, `=>`, ...).
    Operator,
    /// Variable or identifier.
    Variable,
    /// Attribute, property, or tag name.
    Attribute,
    /// Delimiter or punctuation.
    Punctuation,
}

impl SyntaxToken {
    fn from_index(idx: usize) -> Option<Self> {
        match idx {
            0 => Some(Self::Keyword),
            1 => Some(Self::String),
            2 => Some(Self::Comment),
            3 => Some(Self::Function),
            4 => Some(Self::Type),
            5 => Some(Self::Number),
            6 => Some(Self::Operator),
            7 => Some(Self::Variable),
            8 => Some(Self::Attribute),
            9 => Some(Self::Punctuation),
            _ => None,
        }
    }
}

/// A highlighted byte range inside a code block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HighlightSpan {
    /// Byte offset range in `code`.
    pub range: Range<usize>,
    /// Token category.
    pub token: SyntaxToken,
}

/// Highlight `code` for the given language tag. Unknown languages or `"text"`/`"plain"`
/// return an empty list (plain-text fallback).
pub fn highlight_code(lang: Option<&str>, code: &str) -> Vec<HighlightSpan> {
    let Some(raw_lang) = lang else {
        return Vec::new();
    };
    let norm = raw_lang.trim().to_ascii_lowercase();
    if norm.is_empty() || norm == "text" || norm == "plain" || norm == "txt" {
        return Vec::new();
    }

    // Compiling a grammar's queries takes milliseconds, so each one is built once per thread.
    thread_local! {
        static CONFIGS: RefCell<HashMap<String, Option<Rc<HighlightConfiguration>>>> =
            RefCell::default();
    }
    let config = CONFIGS.with_borrow_mut(|configs| {
        configs
            .entry(norm)
            .or_insert_with_key(|lang| {
                let mut config = build_config(lang)?;
                config.configure(HIGHLIGHT_NAMES);
                Some(Rc::new(config))
            })
            .clone()
    });
    let Some(config) = config else {
        return Vec::new();
    };

    let mut highlighter = Highlighter::new();
    let Ok(events) = highlighter.highlight(&config, code.as_bytes(), None, |_| None) else {
        return Vec::new();
    };

    let mut spans = Vec::new();
    let mut stack: Vec<SyntaxToken> = Vec::new();
    for ev in events.flatten() {
        match ev {
            HighlightEvent::HighlightStart(h) => {
                if let Some(tok) = SyntaxToken::from_index(h.0) {
                    stack.push(tok);
                }
            }
            HighlightEvent::HighlightEnd => {
                stack.pop();
            }
            HighlightEvent::Source { start, end } => {
                if let Some(&token) = stack.last()
                    && start < end
                {
                    spans.push(HighlightSpan {
                        range: start..end,
                        token,
                    });
                }
            }
        }
    }
    spans
}

fn build_config(lang: &str) -> Option<HighlightConfiguration> {
    match lang {
        "rs" | "rust" => HighlightConfiguration::new(
            tree_sitter_rust::LANGUAGE.into(),
            "rust",
            tree_sitter_rust::HIGHLIGHTS_QUERY,
            "",
            "",
        )
        .ok(),
        "js" | "javascript" | "jsx" => HighlightConfiguration::new(
            tree_sitter_javascript::LANGUAGE.into(),
            "javascript",
            tree_sitter_javascript::HIGHLIGHT_QUERY,
            "",
            "",
        )
        .ok(),
        "ts" | "typescript" => HighlightConfiguration::new(
            tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            "typescript",
            tree_sitter_typescript::HIGHLIGHTS_QUERY,
            "",
            "",
        )
        .ok(),
        "tsx" => HighlightConfiguration::new(
            tree_sitter_typescript::LANGUAGE_TSX.into(),
            "tsx",
            tree_sitter_typescript::HIGHLIGHTS_QUERY,
            "",
            "",
        )
        .ok(),
        "py" | "python" => HighlightConfiguration::new(
            tree_sitter_python::LANGUAGE.into(),
            "python",
            tree_sitter_python::HIGHLIGHTS_QUERY,
            "",
            "",
        )
        .ok(),
        "c" | "h" => HighlightConfiguration::new(
            tree_sitter_c::LANGUAGE.into(),
            "c",
            tree_sitter_c::HIGHLIGHT_QUERY,
            "",
            "",
        )
        .ok(),
        "go" | "golang" => HighlightConfiguration::new(
            tree_sitter_go::LANGUAGE.into(),
            "go",
            tree_sitter_go::HIGHLIGHTS_QUERY,
            "",
            "",
        )
        .ok(),
        "json" => HighlightConfiguration::new(
            tree_sitter_json::LANGUAGE.into(),
            "json",
            tree_sitter_json::HIGHLIGHTS_QUERY,
            "",
            "",
        )
        .ok(),
        "sh" | "bash" | "zsh" | "shell" => HighlightConfiguration::new(
            tree_sitter_bash::LANGUAGE.into(),
            "bash",
            tree_sitter_bash::HIGHLIGHT_QUERY,
            "",
            "",
        )
        .ok(),
        "html" | "htm" => HighlightConfiguration::new(
            tree_sitter_html::LANGUAGE.into(),
            "html",
            tree_sitter_html::HIGHLIGHTS_QUERY,
            "",
            "",
        )
        .ok(),
        "css" => HighlightConfiguration::new(
            tree_sitter_css::LANGUAGE.into(),
            "css",
            tree_sitter_css::HIGHLIGHTS_QUERY,
            "",
            "",
        )
        .ok(),
        "toml" => HighlightConfiguration::new(
            tree_sitter_toml_ng::LANGUAGE.into(),
            "toml",
            tree_sitter_toml_ng::HIGHLIGHTS_QUERY,
            "",
            "",
        )
        .ok(),
        "yml" | "yaml" => HighlightConfiguration::new(
            tree_sitter_yaml::LANGUAGE.into(),
            "yaml",
            tree_sitter_yaml::HIGHLIGHTS_QUERY,
            "",
            "",
        )
        .ok(),
        _ => None,
    }
}
