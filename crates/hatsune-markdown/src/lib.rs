//! Pure Markdown parser with Typora extensions and source-span mapping.

pub mod ast;
pub mod emoji;
pub mod inline;
pub mod options;
pub mod parse;
pub mod preprocess;
pub mod spans;
pub mod toc;

pub use ast::{
    Block, BlockKind, DiagramKind, DocumentStats, FootnoteDefInfo, Heading, InlinePayload,
    InlineSpan, InlineStyle, ListItem, ParsedDocument, SafeHtmlKind, TableAlign, count_words,
};
pub use inline::{LinkRefs, Segment, SegmentKind, collect_link_refs, parse_link_ref, scan_inline};
pub use parse::{parse, parse_incremental};
pub use spans::{LineIndex, verify_span_invariants};
pub use toc::{SlugGenerator, slugify_heading};
