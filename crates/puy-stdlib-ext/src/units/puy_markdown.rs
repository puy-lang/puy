//! The Markdown to HTML conversion of `puy-markdown` for the Pascal unit `Puy.Markdown`
//! (docs/spec/stdlib/Puy.Markdown/README.md, docs/design/apps.md 3).

#[puy_ext::pascal_module(unit = "Puy.Markdown.Native")]
pub mod native {
    /// Converts `source` to HTML with the fields of `TMarkdownOptions` (a `max_nesting` of 0 or
    /// less is the default depth). A lone surrogate in `source` reads as U+FFFD.
    #[pascal_function]
    pub fn to_html(
        source: &str,
        allow_raw_html: bool,
        allow_unsafe_urls: bool,
        gfm: bool,
        hard_breaks: bool,
        max_nesting: i32,
    ) -> String {
        let options = puy_markdown::Options {
            allow_raw_html,
            allow_unsafe_urls,
            gfm,
            hard_breaks,
            max_nesting: usize::try_from(max_nesting).unwrap_or(0),
        };
        puy_markdown::to_html(source, &options)
    }
}
