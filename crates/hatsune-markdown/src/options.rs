//! comrak configuration aligned with Typora's Markdown dialect.

use comrak::Options;

/// Build comrak `Options` matching Hatsune's Typora compatibility matrix.
pub fn typora_options() -> Options<'static> {
    let mut opts = Options::default();
    // Extension options
    opts.extension.strikethrough = true;
    opts.extension.table = true;
    opts.extension.autolink = true;
    opts.extension.tasklist = true;
    opts.extension.footnotes = true;
    opts.extension.superscript = true;
    opts.extension.subscript = true;
    opts.extension.highlight = true;
    opts.extension.math_dollars = true;
    opts.extension.math_code = true;
    opts.extension.cjk_friendly_emphasis = true;
    opts.extension.front_matter_delimiter = Some("---".to_string());
    opts.extension.header_id_prefix = None; // Handled by hatsune-markdown::toc
    opts.extension.alerts = false;
    opts.extension.wikilinks_title_after_pipe = false;
    opts.extension.wikilinks_title_before_pipe = false;

    // Render options (used only for metadata/sourcepos)
    opts.render.sourcepos = true;
    opts
}
