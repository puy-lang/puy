use std::time::{Duration, Instant};

use crate::{ListKind, NodeKind, Options, parse, to_html};

fn html(source: &str) -> String {
    to_html(source, &Options::default())
}

fn commonmark(source: &str) -> String {
    to_html(
        source,
        &Options {
            gfm: false,
            ..Options::default()
        },
    )
}

fn raw(source: &str, gfm: bool) -> String {
    to_html(
        source,
        &Options {
            allow_raw_html: true,
            gfm,
            ..Options::default()
        },
    )
}

fn nested(source: &str, max_nesting: usize) -> String {
    to_html(
        source,
        &Options {
            max_nesting,
            ..Options::default()
        },
    )
}

// Raw HTML is written as text by default: inline tags in place, an HTML block as a paragraph
// of its text (docs/design/apps.md 3.4).
#[test]
fn raw_html_is_escaped_by_default() {
    assert_eq!(html("a <b>c</b>"), "<p>a &lt;b&gt;c&lt;/b&gt;</p>\n");
    assert_eq!(
        html("<div>\n*a*\n</div>"),
        "<p>&lt;div&gt;\n*a*\n&lt;/div&gt;</p>\n"
    );
    assert_eq!(
        html("<!-- x -->\n\nb"),
        "<p>&lt;!-- x --&gt;</p>\n<p>b</p>\n"
    );
}

// `allow_raw_html` passes raw HTML through unchanged.
#[test]
fn raw_html_passes_when_allowed() {
    let options = Options {
        allow_raw_html: true,
        ..Options::default()
    };
    assert_eq!(to_html("a <b>c</b>", &options), "<p>a <b>c</b></p>\n");
    assert_eq!(
        to_html("<div>\n*a*\n</div>", &options),
        "<div>\n*a*\n</div>\n"
    );
}

// Links and images to code-running or local schemes lose their URL unless allowed; the
// listed image types of `data:` are kept. The check ignores case.
#[test]
fn unsafe_urls_are_emptied() {
    let cases = [
        ("[a](javascript:alert(1))", "<p><a href=\"\">a</a></p>\n"),
        ("[a](JavaScript:x)", "<p><a href=\"\">a</a></p>\n"),
        ("<vbscript:x>", "<p><a href=\"\">vbscript:x</a></p>\n"),
        (
            "<file:///etc/passwd>",
            "<p><a href=\"\">file:///etc/passwd</a></p>\n",
        ),
        (
            "![x](DATA:text/html,x)",
            "<p><img src=\"\" alt=\"x\" /></p>\n",
        ),
        (
            "![x](data:image/png;base64,AA)",
            "<p><img src=\"data:image/png;base64,AA\" alt=\"x\" /></p>\n",
        ),
        (
            "![x](data:image/webp;base64,AA)",
            "<p><img src=\"data:image/webp;base64,AA\" alt=\"x\" /></p>\n",
        ),
        (
            "[a](https://example.com/)",
            "<p><a href=\"https://example.com/\">a</a></p>\n",
        ),
    ];
    for (source, expected) in cases {
        assert_eq!(html(source), expected, "{source}");
    }
    let options = Options {
        allow_unsafe_urls: true,
        ..Options::default()
    };
    assert_eq!(
        to_html("[a](javascript:x)", &options),
        "<p><a href=\"javascript:x\">a</a></p>\n"
    );
}

// `hard_breaks` writes every line ending of a paragraph as `<br />`.
#[test]
fn hard_breaks_option() {
    let options = Options {
        hard_breaks: true,
        ..Options::default()
    };
    assert_eq!(to_html("a\nb", &options), "<p>a<br />\nb</p>\n");
    assert_eq!(html("a\nb"), "<p>a\nb</p>\n");
}

// U+0000 is replaced by U+FFFD.
#[test]
fn nul_is_replaced() {
    assert_eq!(html("a\0b"), "<p>a\u{fffd}b</p>\n");
}

// Block quotes and list items deeper than the limit are read as text, and the two count
// together (docs/design/apps.md 3.6).
#[test]
fn block_nesting_stops_at_limit() {
    assert_eq!(
        nested("> > > a", 2),
        "<blockquote>\n<blockquote>\n<p>&gt; a</p>\n</blockquote>\n</blockquote>\n"
    );
    assert_eq!(
        nested("- - - a", 2),
        "<ul>\n<li>\n<ul>\n<li>- a</li>\n</ul>\n</li>\n</ul>\n"
    );
    assert_eq!(
        nested("> - > a", 2),
        "<blockquote>\n<ul>\n<li>&gt; a</li>\n</ul>\n</blockquote>\n"
    );
}

// Emphasis, links and images deeper than the limit are written back as their source text.
#[test]
fn inline_nesting_stops_at_limit() {
    assert_eq!(
        nested("*a **b *c* b** a*", 2),
        "<p><em>a <strong>b *c* b</strong> a</em></p>\n"
    );
    assert_eq!(
        nested("**[*a*](b)**", 2),
        "<p><strong><a href=\"b\">*a*</a></strong></p>\n"
    );
    assert_eq!(
        nested("*[a](b \"t\")*", 1),
        "<p><em>[a](b &quot;t&quot;)</em></p>\n"
    );
    assert_eq!(
        nested("*![a][r]*\n\n[r]: /u", 1),
        "<p><em>![a][r]</em></p>\n"
    );
    assert_eq!(
        nested("*<http://a>*", 1),
        "<p><em>&lt;http://a&gt;</em></p>\n"
    );
    assert_eq!(nested("~~a ~b~ a~~", 1), "<p><del>a ~b~ a</del></p>\n");
}

// An extended autolink is found after the inlines are limited, and one that would nest
// deeper than the limit is written back as its text too.
#[test]
fn extended_autolinks_stop_at_limit() {
    assert_eq!(
        nested("*x www.a.com y*", 1),
        "<p><em>x www.a.com y</em></p>\n"
    );
    assert_eq!(
        nested("**x *www.a.com* y**", 1),
        "<p><strong>x *www.a.com* y</strong></p>\n"
    );
    assert_eq!(
        nested("*x www.a.com y*", 2),
        "<p><em>x <a href=\"http://www.a.com\">www.a.com</a> y</em></p>\n"
    );
}

// The default limit is 64, and 0 means the default.
#[test]
fn default_nesting_limit_is_64() {
    let deep = format!("{}a", "> ".repeat(70));
    let expected = format!(
        "{}<p>{}a</p>\n{}",
        "<blockquote>\n".repeat(64),
        "&gt; ".repeat(6),
        "</blockquote>\n".repeat(64)
    );
    assert_eq!(html(&deep), expected);
    assert_eq!(nested(&deep, 0), expected);
}

// Reference links copy at most max(10 × input, 64 KiB) bytes of URLs and titles; the
// references after that stay text.
#[test]
fn reference_expansion_is_limited() {
    let url = "a".repeat(10_000);
    let source = format!("[x]: /{url}\n\n{}", "[x] ".repeat(100));
    let out = html(&source);
    // The input is 10,408 bytes, so the budget is 104,080 bytes: ten copies of the 10,001-byte URL.
    assert_eq!(source.len(), 10_408);
    assert_eq!(out.matches("<a href=").count(), 10);
    assert_eq!(out.matches("[x]").count(), 90);
}

// Blocks carry their line and column (from 1, in characters); fenced code keeps its info string.
#[test]
fn block_positions() {
    let doc = parse(
        "# a\n\n- b\n\n  ```x y\n  c\n  ```\n\né > q",
        &Options::default(),
    );
    let blocks: Vec<_> = doc.children(doc.root()).collect();
    assert_eq!(
        doc.node(blocks[0]).kind(),
        &NodeKind::Heading {
            level: 1,
            setext: false
        }
    );
    assert_eq!(
        (doc.node(blocks[0]).line(), doc.node(blocks[0]).column()),
        (1, 1)
    );
    assert_eq!(
        doc.node(blocks[1]).kind(),
        &NodeKind::List {
            kind: ListKind::Bullet(b'-'),
            tight: false
        }
    );
    assert_eq!(
        (doc.node(blocks[1]).line(), doc.node(blocks[1]).column()),
        (3, 1)
    );
    let item = doc
        .node(blocks[1])
        .first_child()
        .expect("the list has an item");
    let code = doc
        .children(item)
        .nth(1)
        .expect("the item has a code block");
    assert_eq!(
        doc.node(code).kind(),
        &NodeKind::CodeBlock {
            fenced: true,
            info: "x y".to_string(),
            literal: "c\n".to_string()
        }
    );
    assert_eq!((doc.node(code).line(), doc.node(code).column()), (5, 3));
    assert_eq!(
        (doc.node(blocks[2]).line(), doc.node(blocks[2]).column()),
        (9, 1)
    );
}

/// Inputs of shapes that take quadratic time in a naive parser, built at a given size.
fn pathological(n: usize) -> Vec<(&'static str, String)> {
    let r = |s: &str, k: usize| s.repeat(k);
    vec![
        ("nested brackets", format!("{}a{}", r("[", n), r("]", n))),
        ("destinations without spaces", r("[a](x", n)),
        ("unclosed emphasis", r("*a ", n)),
        (
            "long delimiter runs",
            format!("{}a{}", r("*", n), r("*", n)),
        ),
        ("alternating delimiters", r("*a_", n)),
        (
            "backtick runs",
            (1..n / 64).map(|k| format!("{}a", r("`", k))).collect(),
        ),
        ("code spans", r("`a` ", n)),
        // A leading `a` makes a paragraph (a line starting with `<!` is an HTML block).
        ("unclosed comments", format!("a{}", r("<!--", n))),
        (
            "unclosed processing instructions",
            format!("a{}", r("<?", n)),
        ),
        ("unclosed declarations", format!("a{}", r("<!A", n))),
        ("unclosed CDATA sections", format!("a{}", r("<![CDATA[", n))),
        ("unclosed attribute values", r("<a b=\"", n)),
        ("escaped title quotes", r("[a](b \"\\\"", n)),
        ("escaped title parentheses", r("[a](b (\\)", n)),
        ("unclosed pointy destinations", r("[a](<", n)),
        ("full references", r("[a][", n)),
        ("links in links", format!("{}a{}", r("[", n), r("](b)", n))),
        (
            "images in images",
            format!("{}a{}", r("![", n), r("](b)", n)),
        ),
        ("deep block quotes", format!("{}a", r(">", n))),
        (
            "table rows of many cells",
            format!("a|b\n-|-\n{}", r("|", n)),
        ),
        (
            "table rows that do not match",
            format!("a\n{}", r("|-|\n|-|-|\n", n / 4)),
        ),
        ("unclosed strikethrough", r("~a ~~a ", n)),
        ("tilde runs", format!("{}a{}", r("~", n), r("~", n))),
        ("www without domains", r("_www.", n)),
        ("www with underscores", format!("www.{}", r("_www.", n))),
        ("URLs without domains", r("(http://", n)),
        ("email addresses without domains", r("a@", n)),
        ("autolink parentheses", format!("www.a.b{}", r(")", n))),
        ("autolink references", format!("www.a.b{}", r("&a;", n))),
        ("deep lists", format!("{}a", r("- ", n))),
        (
            "many references",
            format!("{}{}", r("[x]: /u\n", n), r("[x]", n)),
        ),
    ]
}

fn best_of_three(source: &str) -> Duration {
    (0..3)
        .map(|_| {
            let start = Instant::now();
            let out = html(source);
            let elapsed = start.elapsed();
            assert!(
                out.len() <= 32 * source.len() + 1024,
                "the output grows with the input"
            );
            elapsed
        })
        .min()
        .expect("three runs")
}

// The time grows about linearly with the input on shapes that are quadratic in a naive
// parser (docs/design/apps.md 3.6): sixteen times the input takes at most twice sixteen times
// as long, far from the 256 times of a quadratic algorithm (the ratios alone are 15 to 21 on
// x86_64 and 13 to 18 on linux-arm64).
// A shape over the bound is measured again, up to five attempts: on a busy machine (the
// 2-CPU linux-arm64 runner) a single measurement jumps 4 to 7 times at random, but a
// quadratic path stays far over the bound on every attempt.
#[test]
fn pathological_inputs_take_linear_time() {
    let small = pathological(2_000);
    let large = pathological(32_000);
    let within =
        |(small, large): (Duration, Duration)| large.as_secs_f64() / small.as_secs_f64() < 32.0;
    for ((name, small), (_, large)) in small.iter().zip(&large) {
        let mut attempts = Vec::new();
        for _ in 0..5 {
            let t_small = best_of_three(small).max(Duration::from_micros(200));
            let t_large = best_of_three(large);
            attempts.push((t_small, t_large));
            if within((t_small, t_large)) {
                break;
            }
        }
        let (t_small, t_large) = *attempts.last().expect("at least one attempt");
        assert!(
            within((t_small, t_large)),
            "{name}: {t_small:?} for {} bytes, {t_large:?} for {} bytes (attempts: {attempts:?})",
            small.len(),
            large.len()
        );
    }
}

// Random sequences of Markdown syntax never panic (with the limits set low to exercise them).
#[test]
fn random_inputs_do_not_panic() {
    let pieces = [
        "*",
        "_",
        "`",
        "[",
        "]",
        "(",
        ")",
        "<",
        ">",
        "!",
        "\\",
        "&",
        "#",
        ";",
        "-",
        "+",
        "=",
        "~",
        " ",
        "  ",
        "\t",
        "\n",
        "\n\n",
        "\r",
        "a",
        "1.",
        "2)",
        "é",
        "ẞ",
        "&amp;",
        "&#x41;",
        "<!--",
        "-->",
        "<a href=\"x\">",
        "</a>",
        "<div>",
        "http://x",
        "@",
        "\"",
        "'",
        ":",
        "    ",
        "> ",
        "- ",
        "```",
        "~~~",
        "\0",
        "<?",
        "?>",
        "<![CDATA[",
        "]]>",
        "\u{3000}",
        "|",
        "| a |",
        "|---|",
        ":-:",
        "\\|",
        "[ ] ",
        "[x] ",
        "www.",
        "a.b",
        "a_b",
        "https://",
        "<script>",
        "</title>",
    ];
    let options = [
        Options::default(),
        Options {
            allow_raw_html: true,
            allow_unsafe_urls: true,
            gfm: true,
            hard_breaks: true,
            max_nesting: 2,
        },
        Options {
            gfm: false,
            ..Options::default()
        },
    ];
    // xorshift64, seeded with a fixed value so that a failure can be reproduced.
    let mut state: u64 = 0x2545_f491_4f6c_dd1d;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    for _ in 0..5_000 {
        let len = (next() % 48) as usize;
        let source: String = (0..len)
            .map(|_| pieces[(next() % pieces.len() as u64) as usize])
            .collect();
        for options in &options {
            to_html(&source, options);
        }
    }
}

// A link label has at most 999 characters (counted as characters, not bytes), both in
// a full reference and in a definition.
#[test]
fn link_labels_have_at_most_999_characters() {
    for (len, linked) in [(999, true), (1000, false)] {
        let label = "é".repeat(len);
        let full = html(&format!("[a][{label}]\n\n[{label}]: /u"));
        assert_eq!(full.contains("<a href=\"/u\">a</a>"), linked, "{len}");
    }
}

// A GFM table: cells beyond the header's count are dropped, missing ones are empty, `\|` is a
// pipe in a cell (also in a code span), and the colons of the delimiter row align the columns.
#[test]
fn table_cells_and_alignment() {
    assert_eq!(
        html("| a | b | c |\n|:--|:-:|--:|\n| 1 | 2 | 3 | 4 |\n| 5 |\n| `\\|` | x\\|y |"),
        "<table>\n<thead>\n<tr>\n\
         <th align=\"left\">a</th>\n<th align=\"center\">b</th>\n<th align=\"right\">c</th>\n\
         </tr>\n</thead>\n<tbody>\n\
         <tr>\n<td align=\"left\">1</td>\n<td align=\"center\">2</td>\n<td align=\"right\">3</td>\n</tr>\n\
         <tr>\n<td align=\"left\">5</td>\n<td align=\"center\"></td>\n<td align=\"right\"></td>\n</tr>\n\
         <tr>\n<td align=\"left\"><code>|</code></td>\n<td align=\"center\">x|y</td>\n<td align=\"right\"></td>\n</tr>\n\
         </tbody>\n</table>\n"
    );
}

// The lines of a paragraph before the header row stay a paragraph, and a header whose cell
// count differs from the delimiter row's is no table.
#[test]
fn table_header_is_the_last_line() {
    assert_eq!(
        html("intro\na | b\n--|--"),
        "<p>intro</p>\n<table>\n<thead>\n<tr>\n<th>a</th>\n<th>b</th>\n</tr>\n</thead>\n</table>\n"
    );
    assert_eq!(html("a | b\n--|--|--"), "<p>a | b\n--|--|--</p>\n");
}

// Short rows are padded with empty cells only up to a budget (the larger of the input length
// and 65,536 cells), so that a wide header over many short rows keeps the output
// proportional to the input; rows after the budget is spent are written short.
#[test]
fn table_padding_is_limited() {
    let columns = 1_000;
    let header = format!("{}\n{}\n", "|a".repeat(columns), "|-".repeat(columns));
    // 10 rows fit in the 65,536-cell budget; of 200 rows only the first 65 are padded
    // (65 * 999 = 64,935 <= 65,536 < 66 * 999).
    for (rows, expected) in [(10usize, 9_990), (200, 64_935)] {
        let source = format!("{header}{}", "x\n".repeat(rows));
        let out = html(&source);
        assert_eq!(out.matches("<td></td>").count(), expected, "{rows} rows");
        assert_eq!(out.matches("<tr>").count(), rows + 1, "{rows} rows");
    }
}

// `~~x~~` and `~x~` are strikethrough when the runs have the same length; a run of three or
// more tildes is text.
#[test]
fn strikethrough_runs() {
    assert_eq!(html("~~a~~ ~b~"), "<p><del>a</del> <del>b</del></p>\n");
    assert_eq!(html("a ~~~b~~~"), "<p>a ~~~b~~~</p>\n");
    assert_eq!(html("~~a~"), "<p>~~a~</p>\n");
    assert_eq!(html("~~*a*~~"), "<p><del><em>a</em></del></p>\n");
}

// A list item whose paragraph starts with `[ ]` or `[x]` and whitespace gets a disabled
// checkbox; other brackets stay text.
#[test]
fn task_list_items() {
    assert_eq!(
        html("- [ ] a\n- [x] b\n- [X] c\n- [y] d\n- [ ]"),
        "<ul>\n\
         <li><input type=\"checkbox\" disabled=\"\" /> a</li>\n\
         <li><input type=\"checkbox\" checked=\"\" disabled=\"\" /> b</li>\n\
         <li><input type=\"checkbox\" checked=\"\" disabled=\"\" /> c</li>\n\
         <li>[y] d</li>\n\
         <li>[ ]</li>\n\
         </ul>\n"
    );
    assert_eq!(html("[ ] a"), "<p>[ ] a</p>\n");
}

// With `gfm` off the same input reads as CommonMark: no table, no strikethrough, no task list
// item, no extended autolink.
#[test]
fn gfm_off_is_commonmark() {
    assert_eq!(
        commonmark("| a |\n|---|\n| b |"),
        "<p>| a |\n|---|\n| b |</p>\n"
    );
    assert_eq!(commonmark("~~a~~"), "<p>~~a~~</p>\n");
    assert_eq!(commonmark("- [x] a"), "<ul>\n<li>[x] a</li>\n</ul>\n");
    assert_eq!(
        commonmark("www.example.com a@b.c"),
        "<p>www.example.com a@b.c</p>\n"
    );
}

// The tag filter applies only when raw HTML is allowed: it writes the `<` of the nine listed
// elements as `&lt;` (in any case, in blocks and inline) and leaves the other tags alone.
// Without `allow_raw_html` all raw HTML is escaped anyway; with `gfm` off nothing is filtered.
#[test]
fn tag_filter() {
    assert_eq!(
        raw("<b>a</b> <script>x</script> <SCRIPT/>", true),
        "<p><b>a</b> &lt;script>x&lt;/script> &lt;SCRIPT/></p>\n"
    );
    assert_eq!(
        raw("<div>\n<iframe src=\"x\"></iframe>\n</div>", true),
        "<div>\n&lt;iframe src=\"x\">&lt;/iframe>\n</div>\n"
    );
    assert_eq!(raw("a <scripts>", true), "<p>a <scripts></p>\n");
    assert_eq!(
        html("<b>a</b> <script>x</script>"),
        "<p>&lt;b&gt;a&lt;/b&gt; &lt;script&gt;x&lt;/script&gt;</p>\n"
    );
    assert_eq!(
        raw("<b>a</b> <script>x</script>", false),
        "<p><b>a</b> <script>x</script></p>\n"
    );
}

// Extended autolinks: `www.` gets `http://`, an email address `mailto:`; a `javascript:` URL
// is no extended autolink (only `http`, `https` and `ftp` are), and the unsafe-URL rule still
// empties it in a written autolink.
#[test]
fn extended_autolink_urls() {
    assert_eq!(
        html("www.example.com/a?b=1."),
        "<p><a href=\"http://www.example.com/a?b=1\">www.example.com/a?b=1</a>.</p>\n"
    );
    assert_eq!(
        html("mail a.b@example.com"),
        "<p>mail <a href=\"mailto:a.b@example.com\">a.b@example.com</a></p>\n"
    );
    assert_eq!(html("javascript:alert(1)"), "<p>javascript:alert(1)</p>\n");
    assert_eq!(
        html("<javascript:alert(1)>"),
        "<p><a href=\"\">javascript:alert(1)</a></p>\n"
    );
    // Not inside a link, and not right after other text or a code span.
    assert_eq!(
        html("[www.a.com](/x) aswww.a.com `c`www.a.com"),
        "<p><a href=\"/x\">www.a.com</a> aswww.a.com <code>c</code>www.a.com</p>\n"
    );
    // After an emphasis delimiter.
    assert_eq!(
        html("*www.a.com*"),
        "<p><em><a href=\"http://www.a.com\">www.a.com</a></em></p>\n"
    );
}

// The named character references are found in the packed table (one string and offsets):
// the first and the last entry, an entry of two characters, a prefix of a name and a name
// that is not one are left as text.
#[test]
fn named_references_from_the_packed_table() {
    for (source, expected) in [
        ("&AElig;", "<p>\u{c6}</p>\n"),
        ("&zwnj;", "<p>\u{200c}</p>\n"),
        ("&ngE;", "<p>\u{2267}\u{338}</p>\n"),
        ("&amp;", "<p>&amp;</p>\n"),
        ("&AEli;", "<p>&amp;AEli;</p>\n"),
        ("&zzz;", "<p>&amp;zzz;</p>\n"),
    ] {
        assert_eq!(html(source), expected, "{source}");
    }
}
