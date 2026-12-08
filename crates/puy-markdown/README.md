# puy-markdown

Parse CommonMark Markdown and render it to HTML, for `Puy.Markdown` and `puy doc`.
No dependencies and no I/O; builds for WASM.

```rust
use puy_markdown::{Options, to_html};

assert_eq!(to_html("# Hi\n\n*a* <b>", &Options::default()), "<h1>Hi</h1>\n<p><em>a</em> &lt;b&gt;</p>\n");

let raw = Options { allow_raw_html: true, ..Options::default() };
assert_eq!(to_html("*a* <b>", &raw), "<p><em>a</em> <b></p>\n");
```

- Follows CommonMark 0.31.2 and GFM 0.29-gfm. The HTML has the form of the specification's examples (`<br />`, `<hr />`, a line ending after each block).
- `gfm` (true by default) turns on the GFM extensions: tables, strikethrough (`~~x~~`, `~x~`), task list items (`<input type="checkbox" disabled="" />`), extended autolinks (`www.`, `http://`, `https://`, `ftp://` and email addresses) and, with `allow_raw_html`, the tag filter (the `<` of the tags of nine elements such as `<script>` is written as `&lt;`). When false, the input is read as plain CommonMark.
- By default raw HTML (blocks and inline tags) is escaped and written as text; an HTML block becomes a paragraph (`<p>`) of its text. `allow_raw_html` passes it through without sanitizing, for trusted input only.
- By default a link or image whose URL starts with `javascript:`, `vbscript:`, `file:` or `data:` (except `data:image/png`, `gif`, `jpeg` and `webp`) gets an empty `href` or `src`. `allow_unsafe_urls` keeps them.
- `parse` returns the tree (`Document`): nodes in one array, linked to their parent and siblings. Block nodes carry their starting line and column (from 1, the column in Unicode scalar values).
- Limits: block quotes and list items nest at most `max_nesting` levels (64 by default), and so do emphasis, links and images; markers beyond it are read as text. The URLs and titles copied from reference definitions add up to at most ten times the input or 64 KiB, whichever is larger; reference links beyond that stay text. On any input, the time and the size of the output grow about linearly with the input. The padding of short table rows adds up to at most the input length in bytes or 65,536 empty cells, whichever is larger.
- The tests of the specification examples read the CommonMark and GFM specifications from paths given in `PUY_MARKDOWN_COMMONMARK_SPEC` and `PUY_MARKDOWN_GFM_SPEC` and do nothing without them; the examples are licensed under CC BY-SA 4.0 and are not part of this crate.
