use crate::{Datetime, Item, MAX_DEPTH, Table, Value, parse};

/// The tree as a compact text: tables `{k: v, …}` (`{~ …}` when inline), arrays `[…]` (`[[…]]`
/// for an array of tables), strings quoted with Rust's escapes, date-times as written in TOML.
fn show(t: &Table) -> String {
    let mut out = String::from(if t.is_inline() { "{~" } else { "{" });
    for (i, (k, v)) in t.iter().enumerate() {
        out.push_str(if i == 0 { "" } else { ", " });
        out.push_str(&format!("{k:?}: {}", show_item(v)));
    }
    out.push('}');
    out
}

fn show_datetime(d: &Datetime) -> String {
    let mut out = String::new();
    if let Some(date) = d.date {
        out.push_str(&format!(
            "{:04}-{:02}-{:02}",
            date.year, date.month, date.day
        ));
    }
    if let Some(time) = d.time {
        if d.date.is_some() {
            out.push('T');
        }
        out.push_str(&format!(
            "{:02}:{:02}:{:02}",
            time.hour, time.minute, time.second
        ));
        if time.nanosecond != 0 {
            out.push_str(&format!(".{:09}", time.nanosecond));
        }
    }
    if let Some(offset) = d.offset {
        out.push_str(&format!("{offset:+}m"));
    }
    out
}

fn show_item(item: &Item) -> String {
    match &item.value {
        Value::String(s) => format!("{s:?}"),
        Value::Integer(i) => i.to_string(),
        Value::Float(f) => format!("{f:?}"),
        Value::Boolean(b) => b.to_string(),
        Value::Datetime(d) => show_datetime(d),
        Value::Array(a) => {
            let inner: Vec<String> = a.items().iter().map(show_item).collect();
            if a.is_array_of_tables() {
                format!("[[{}]]", inner.join(", "))
            } else {
                format!("[{}]", inner.join(", "))
            }
        }
        Value::Table(t) => show(t),
    }
}

fn ok(src: &str) -> String {
    match parse(src) {
        Ok(t) => show(&t),
        Err(e) => panic!("{src:?}: {e}"),
    }
}

fn err(src: &str) -> String {
    match parse(src) {
        Ok(t) => panic!("{src:?} parsed as {}", show(&t)),
        Err(e) => e.to_string(),
    }
}

// Key/value pairs of every kind of key, in the order of the input.
#[test]
fn keys_of_every_form() {
    assert_eq!(
        ok("bare_key-1 = 1\n\"quoted key\" = 2\n'literal' = 3\n1234 = 4\n\"\" = 5\n"),
        r#"{"bare_key-1": 1, "quoted key": 2, "literal": 3, "1234": 4, "": 5}"#
    );
}

// Dotted keys make tables, with spaces around the dots; a float-looking key is two keys.
#[test]
fn dotted_keys_make_tables() {
    assert_eq!(
        ok("a . b.\"c d\" = 1\na.e = 2\n3.14 = 'pi'\n"),
        r#"{"a": {"b": {"c d": 1}, "e": 2}, "3": {"14": "pi"}}"#
    );
}

// The escapes of a basic string and a literal string kept as written.
#[test]
fn strings_and_escapes() {
    assert_eq!(
        ok(r#"a = "\b\t\n\f\r\"\\\u00e9\U0001F600"
b = 'C:\path\"x"'
"#),
        "{\"a\": \"\\u{8}\\t\\n\\u{c}\\r\\\"\\\\é😀\", \"b\": \"C:\\\\path\\\\\\\"x\\\"\"}"
    );
}

// Multi-line strings: the first line ending trimmed, CR LF read as LF, the line-ending
// backslash, and up to two quotes before the closing ones.
#[test]
fn multiline_strings() {
    assert_eq!(ok("a = \"\"\"\nx\r\ny\"\"\""), r#"{"a": "x\ny"}"#);
    assert_eq!(
        ok("a = \"\"\"one \\\n   \n  two\"\"\""),
        r#"{"a": "one two"}"#
    );
    assert_eq!(ok("a = \"\"\"\"q\"\"\"\"\""), r#"{"a": "\"q\"\""}"#);
    assert_eq!(ok("a = '''\n\\n ''x'''''"), r#"{"a": "\\n ''x''"}"#);
}

// Integers in every base, with underscores, and their limits.
#[test]
fn integers() {
    assert_eq!(
        ok(
            "a = +99\nb = -17\nc = 1_000\nd = 0xDEAD_beef\ne = 0o755\nf = 0b1101\ng = 9223372036854775807\nh = -9223372036854775808\ni = -0\n"
        ),
        r#"{"a": 99, "b": -17, "c": 1000, "d": 3735928559, "e": 493, "f": 13, "g": 9223372036854775807, "h": -9223372036854775808, "i": 0}"#
    );
}

// Floats: fractions, exponents, underscores and the special values.
#[test]
fn floats() {
    assert_eq!(
        ok(
            "a = 3.1415\nb = -0.01\nc = 5e+22\nd = 1e06\ne = -2E-2\nf = 6.626e-34\ng = 224_617.445_991\nh = 0e0\ni = -0.0\n"
        ),
        r#"{"a": 3.1415, "b": -0.01, "c": 5e22, "d": 1000000.0, "e": -0.02, "f": 6.626e-34, "g": 224617.445991, "h": 0.0, "i": -0.0}"#
    );
    assert_eq!(
        ok("a = inf\nb = +inf\nc = -inf"),
        r#"{"a": inf, "b": inf, "c": -inf}"#
    );
    let t = parse("a = nan\nb = -nan\nc = +nan").expect("valid");
    for k in ["a", "b", "c"] {
        assert!(
            matches!(t.get(k).map(|i| &i.value), Some(Value::Float(f)) if f.is_nan()),
            "{k}"
        );
    }
}

// The four kinds of date-time, the delimiters, the offsets and the fraction cut at nanoseconds.
#[test]
fn datetimes() {
    assert_eq!(
        ok(
            "a = 1979-05-27T07:32:00Z\nb = 1979-05-27t00:32:00.999999-07:00\nc = 1979-05-27 07:32:00\nd = 1979-05-27\ne = 07:32:00.1234567891\nf = 2000-02-29T00:00:00+05:30\n"
        ),
        r#"{"a": 1979-05-27T07:32:00+0m, "b": 1979-05-27T00:32:00.999999000-420m, "c": 1979-05-27T07:32:00, "d": 1979-05-27, "e": 07:32:00.123456789, "f": 2000-02-29T00:00:00+330m}"#
    );
    // A space not followed by a time ends the date
    assert_eq!(ok("a = 1979-05-27 # comment"), r#"{"a": 1979-05-27}"#);
}

// Arrays across lines, with comments and a trailing comma, mixed kinds and nested.
#[test]
fn arrays() {
    assert_eq!(
        ok("a = [\n  1, # one\n  'two',\n  [3.0, {x = 4}],\n]\nb = []\n"),
        r#"{"a": [1, "two", [3.0, {~"x": 4}]], "b": []}"#
    );
}

// Inline tables are marked inline, with the tables of their dotted keys.
#[test]
fn inline_tables() {
    assert_eq!(
        ok("p = { x = 1, y.z = 2, y.w = 3 }\ne = {}"),
        r#"{"p": {~"x": 1, "y": {~"z": 2, "w": 3}}, "e": {~}}"#
    );
}

// Headers: implicit parents defined later, sub-tables of dotted-key tables, arrays of tables
// with their sub-tables going to the last element.
#[test]
fn tables_and_arrays_of_tables() {
    assert_eq!(
        ok(
            "top = 0\n[a.b]\nc = 1\n[a]\nd = 2\n[[f]]\nn = 1\n[f.s]\nx = 1\n[[f]]\nn = 2\n[ g . h ]\n"
        ),
        r#"{"top": 0, "a": {"b": {"c": 1}, "d": 2}, "f": [[{"n": 1, "s": {"x": 1}}, {"n": 2}]], "g": {"h": {}}}"#
    );
    // A dotted key defines a table a header made only as a parent
    assert_eq!(
        ok("[a.b.c]\n[a]\nb.d = 1\n"),
        r#"{"a": {"b": {"c": {}, "d": 1}}}"#
    );
    assert_eq!(
        ok("[fruit]\napple.color = 'red'\n[fruit.apple.texture]\nsmooth = true\n"),
        r#"{"fruit": {"apple": {"color": "red", "texture": {"smooth": true}}}}"#
    );
}

// A byte order mark at the start is skipped; CR LF ends lines; comments anywhere.
#[test]
fn bom_line_endings_and_comments() {
    assert_eq!(
        ok("\u{feff}# c\r\na = 1 # c\r\n\r\n[t] # c\r\n"),
        r#"{"a": 1, "t": {}}"#
    );
    assert_eq!(ok(""), "{}");
}

// Each kind of error, with its line and column.
#[test]
fn errors() {
    let cases = [
        ("a = 1\nb", "expected '=' after a key at line 2, column 2"),
        ("= 1", "expected a key at line 1, column 1"),
        ("a =", "expected a value at line 1, column 4"),
        (
            "a = 1 2",
            "expected the end of the line at line 1, column 7",
        ),
        (
            "a = 1\na = 2",
            "key `a` is already defined at line 2, column 1",
        ),
        (
            "a.b = 1\na.b = 2",
            "key `a.b` is already defined at line 2, column 3",
        ),
        ("a = 1\na.b = 2", "`a` is not a table at line 2, column 1"),
        (
            "[a]\n[a]",
            "table `a` is already defined at line 2, column 2",
        ),
        (
            "a.b = 1\n[a]",
            "table `a` is already defined at line 2, column 2",
        ),
        (
            "[a.b]\n[a]\nb.c = 1",
            "table `a.b` is already defined and cannot be extended with a dotted key at line 3, column 1",
        ),
        (
            "[a.b.c]\n[a]\nb.d = 1\n[a.b]",
            "table `a.b` is already defined at line 4, column 4",
        ),
        (
            "[a.b.c]\n[a]\nb.c.t = 1",
            "table `a.b.c` is already defined and cannot be extended with a dotted key at line 3, column 3",
        ),
        (
            "a = {}\n[a.b]",
            "`a` is an inline table and cannot be extended at line 2, column 2",
        ),
        (
            "a = {b = {}, b.c = 1}",
            "`b` is an inline table and cannot be extended at line 1, column 14",
        ),
        (
            "a = []\n[[a]]",
            "`a` is an array of values and cannot be extended with `[[…]]` at line 2, column 3",
        ),
        (
            "[a]\n[[a]]",
            "`a` is already defined as a table at line 2, column 3",
        ),
        (
            "[[a]]\n[a]",
            "`a` is already defined as an array of tables at line 2, column 2",
        ),
        ("[a", "expected ']' after the header at line 1, column 3"),
        ("[[a]", "expected ']]' after the header at line 1, column 4"),
        ("a = \"x", "unterminated string at line 1, column 5"),
        ("a = 'x\ny'", "unterminated string at line 1, column 5"),
        ("a = \"\"\"x", "unterminated string at line 1, column 5"),
        ("a = \"\\q\"", "invalid escape sequence at line 1, column 6"),
        (
            "a = \"\\uD800\"",
            "invalid Unicode scalar value in an escape sequence at line 1, column 6",
        ),
        (
            "a = \"\u{1}\"",
            "control character U+0001 in a string at line 1, column 6",
        ),
        (
            "a = 1 # \u{7f}",
            "control character U+007F in a comment at line 1, column 9",
        ),
        (
            "a = 1\r",
            "a carriage return must be followed by a line feed at line 1, column 6",
        ),
        (
            "a = \"\"\"x\"\"\"\"\"\"",
            "too many quotes at the end of a multi-line string at line 1, column 14",
        ),
        ("a = 01", "invalid number `01` at line 1, column 5"),
        ("a = 1__0", "invalid number `1__0` at line 1, column 5"),
        ("a = _1", "expected a value at line 1, column 5"),
        ("a = 1.", "invalid number `1.` at line 1, column 5"),
        ("a = .5", "expected a value at line 1, column 5"),
        ("a = 1e", "invalid number `1e` at line 1, column 5"),
        ("a = +0x1", "invalid number `+0x1` at line 1, column 5"),
        (
            "a = 9223372036854775808",
            "integer `9223372036854775808` is out of range at line 1, column 5",
        ),
        (
            "a = 0x8000000000000000",
            "integer `0x8000000000000000` is out of range at line 1, column 5",
        ),
        (
            "a = 1e400",
            "float `1e400` is out of range at line 1, column 5",
        ),
        ("a = 2023-02-29", "invalid date at line 1, column 5"),
        ("a = 2023-13-01", "invalid date at line 1, column 5"),
        ("a = 24:00:00", "invalid time at line 1, column 5"),
        ("a = 12:00", "invalid time at line 1, column 5"),
        (
            "a = 1979-05-27T07:32:60",
            "invalid time at line 1, column 16",
        ),
        (
            "a = 1979-05-27T07:32:00+24:00",
            "invalid offset at line 1, column 24",
        ),
        (
            "a = [1 2]",
            "expected ',' or ']' in an array at line 1, column 8",
        ),
        ("a = [,]", "expected a value at line 1, column 6"),
        ("a = {b = 1,}", "expected a key at line 1, column 12"),
        (
            "a = {b = 1\n}",
            "expected ',' or '}' in an inline table at line 1, column 11",
        ),
        ("a = tru", "expected a value at line 1, column 5"),
        // The column counts Unicode scalar values
        ("\"é😀\" = x", "expected a value at line 1, column 8"),
    ];
    for (src, expected) in cases {
        assert_eq!(err(src), expected, "{src:?}");
    }
}

// The depth counts the top-level table: 511 nested arrays fit, 512 do not; the same for the
// tables of headers and of dotted keys.
#[test]
fn nesting_depth_limit() {
    let arrays = |n: usize| format!("a = {}{}", "[".repeat(n), "]".repeat(n));
    assert!(parse(&arrays(MAX_DEPTH - 1)).is_ok());
    assert_eq!(
        err(&arrays(MAX_DEPTH)),
        "maximum nesting depth of 512 exceeded at line 1, column 516"
    );
    let header = |n: usize| format!("[{}]", vec!["k"; n].join("."));
    assert!(parse(&header(MAX_DEPTH - 1)).is_ok());
    assert!(err(&header(MAX_DEPTH)).starts_with("maximum nesting depth of 512 exceeded"));
    let dotted = |n: usize| format!("{} = 1", vec!["k"; n].join("."));
    // The last part of a dotted key names the value, not a table
    assert!(parse(&dotted(MAX_DEPTH)).is_ok());
    assert!(err(&dotted(MAX_DEPTH + 1)).starts_with("maximum nesting depth of 512 exceeded"));
    let inline = |n: usize| format!("a = {}1{}", "{b=".repeat(n), "}".repeat(n));
    assert!(parse(&inline(MAX_DEPTH - 1)).is_ok());
    assert!(err(&inline(MAX_DEPTH)).starts_with("maximum nesting depth of 512 exceeded"));
    // Far past the limit, the error comes before any deep tree is made (no deep recursion)
    for src in [
        arrays(100_000),
        header(100_000),
        dotted(100_000),
        format!("a = {}", "{b=".repeat(100_000)),
    ] {
        assert!(
            err(&src).starts_with("maximum nesting depth of 512 exceeded"),
            "{}",
            &src[..20]
        );
    }
}

// The offsets of the values point at their first byte.
#[test]
fn item_offsets() {
    let t = parse("a = 1\n[b]\nc = 'x'").expect("valid");
    assert_eq!(t.get("a").map(|i| i.offset), Some(4));
    assert_eq!(t.get("b").map(|i| i.offset), Some(7));
}

// The key ranges cover the key as written (quotes included), the last part of a dotted key or a
// header, and the part a table was first made by.
#[test]
fn key_ranges() {
    let src = "a = 1\n\"q k\" = 2\nd.e = 3\n[x.y]\n[x]\nz = { 'w' = 4 }";
    let t = parse(src).expect("valid");
    let shown = |t: &Table, k: &str| t.key_range(k).map(|r| &src[r]);
    assert_eq!(shown(&t, "a"), Some("a"));
    assert_eq!(shown(&t, "q k"), Some("\"q k\""));
    assert_eq!(shown(&t, "d"), Some("d"));
    let Some(Item {
        value: Value::Table(d),
        ..
    }) = t.get("d")
    else {
        panic!("`d` is a table");
    };
    assert_eq!(d.key_range("e"), Some(18..19));
    assert_eq!(t.key_range("x"), Some(25..26));
    let Some(Item {
        value: Value::Table(x),
        ..
    }) = t.get("x")
    else {
        panic!("`x` is a table");
    };
    assert_eq!(x.key_range("y"), Some(27..28));
    let Some(Item {
        value: Value::Table(z),
        ..
    }) = x.get("z")
    else {
        panic!("`z` is a table");
    };
    assert_eq!(shown(z, "w"), Some("'w'"));
    assert_eq!(t.key_range("missing"), None);
}

// Inputs made of random pieces of TOML never panic.
#[test]
fn random_inputs_do_not_panic() {
    let pieces = [
        "a",
        "=",
        " ",
        "\n",
        "\r",
        "[",
        "]",
        "{",
        "}",
        ",",
        ".",
        "\"",
        "'",
        "\"\"\"",
        "'''",
        "\\",
        "#",
        "1",
        "0x",
        "e",
        "+",
        "-",
        ":",
        "T",
        "Z",
        "1979-05-27",
        "07:32:00",
        "é",
        "\u{1}",
        "_",
        "inf",
        "nan",
        "true",
    ];
    let mut seed: u64 = 0x2545_f491_4f6c_dd1d;
    for _ in 0..20_000 {
        let mut src = String::new();
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let len = (seed % 24) as usize;
        for _ in 0..len {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            src.push_str(pieces[(seed % pieces.len() as u64) as usize]);
        }
        let _ = parse(&src);
    }
}
