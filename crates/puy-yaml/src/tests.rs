use std::rc::Rc;

use crate::{MAX_DEPTH, MAX_NODES, Node, Value, Version, parse, parse_all};

/// The tree as a compact text: mappings `{k: v, …}` and sequences `[…]` (after a `~` when
/// written in brackets), strings quoted with Rust's escapes.
fn show(node: &Node) -> String {
    let mark = if node.is_flow() { "~" } else { "" };
    match &node.value {
        Value::Null => "null".into(),
        Value::Boolean(b) => b.to_string(),
        Value::Integer(i) => i.to_string(),
        Value::Float(f) => format!("{f:?}"),
        Value::String(s) => format!("{s:?}"),
        Value::Sequence(items) => {
            let items: Vec<String> = items.iter().map(|node| show(node)).collect();
            format!("{mark}[{}]", items.join(", "))
        }
        Value::Mapping(pairs) => {
            let pairs = pairs.iter();
            let pairs: Vec<String> = pairs.map(|(k, v)| format!("{k}: {}", show(v))).collect();
            format!("{mark}{{{}}}", pairs.join(", "))
        }
    }
}

fn read(source: &str, version: Version) -> String {
    match parse_all(source, version) {
        Ok(documents) => {
            let documents: Vec<String> = documents.iter().map(|node| show(node)).collect();
            documents.join(" | ")
        }
        Err(e) => format!("{}:{} {}", e.line, e.column, e.message),
    }
}

#[track_caller]
fn check(cases: &[(&str, &str)]) {
    for (source, expected) in cases {
        assert_eq!(read(source, Version::V1_2), *expected, "{source:?}");
    }
}

// Block sequences and mappings nest by their columns; an entry may hold a collection on its own
// line, and a sequence may be as far left as the key it is the value of.
#[test]
fn block_collections() {
    check(&[
        (
            "a: 1\nb:\n  c: x\n  d:\nlast: y",
            r#"{a: 1, b: {c: "x", d: null}, last: "y"}"#,
        ),
        (
            "- 1\n-\n- - 2\n  - 3\n- k: v\n  l: w\n",
            r#"[1, null, [2, 3], {k: "v", l: "w"}]"#,
        ),
        ("a:\n- 1\n- 2\nb:\n  - 3\n", "{a: [1, 2], b: [3]}"),
        (
            "? a\n: - 1\n  - 2\n? b\n? c\n: 3\n",
            "{a: [1, 2], b: null, c: 3}",
        ),
        (": x\n", r#"{: "x"}"#),
        ("  a: 1\n  b: 2\n", "{a: 1, b: 2}"),
        ("a: 1\r\nb: 2\rc: 3\n", "{a: 1, b: 2, c: 3}"),
        ("# x\na: 1 # y\n\n  # z\nb: 2#3\n", r##"{a: 1, b: "2#3"}"##),
    ]);
}

#[test]
fn flow_collections() {
    check(&[
        ("[]", "~[]"),
        ("{}", "~{}"),
        (
            "[1, [a b, ], {c: d, e, f: }]",
            r#"~[1, ~["a b"], ~{c: "d", e: null, f: null}]"#,
        ),
        (r#"{"a":1, "b" : 2, 'c':[3]}"#, "~{a: 1, b: 2, c: ~[3]}"),
        ("[a: 1, ? b : 2, : 3]", "~[~{a: 1}, ~{b: 2}, ~{: 3}]"),
        ("a: [1, # x\n  2\n]\n", "{a: ~[1, 2]}"),
        ("{a\n b: c\n d}", r#"~{a b: "c d"}"#),
        ("[a:b, -1, -x]", r#"~["a:b", -1, "-x"]"#),
    ]);
}

// The lines of a scalar are joined with a space, an empty line between them stays a line break;
// a literal scalar keeps its lines, and `+` and `-` say what is done with the breaks at its end.
#[test]
fn scalars_of_many_lines() {
    check(&[
        ("a: b\n  c\n\n  d\ne: f", r#"{a: "b c\nd", e: "f"}"#),
        ("'it''s \n\n  x'", r#""it's\nx""#),
        ("\"a \\\n   b\\n\\\n   \\ c\"", r#""a b\n c""#),
        (
            "a: |\n  x\n    y\n\n  z\n\nb: 1",
            r#"{a: "x\n  y\n\nz\n", b: 1}"#,
        ),
        (
            "- |-\n x\n\n- |+\n x\n\n- |\n\n- >+\n\n",
            r#"["x", "x\n\n", "", "\n"]"#,
        ),
        (">\n  a\n  b\n\n  c\n    d\n  e\n", r#""a b\nc\n  d\ne\n""#),
        ("a: |2\n    x\n   y\n", r#"{a: "  x\n y\n"}"#),
        ("|\n a", r#""a\n""#),
        ("--- |-\n  \n---\nb\n", r#""" | "b""#),
        ("--- |\nx: y\n--- |\nz", r#""x: y\n" | "z\n""#),
    ]);
}

#[test]
fn escapes() {
    check(&[
        (
            r#""\0\a\b\t\n\v\f\r\e\ \"\/\\""#,
            r#""\0\u{7}\u{8}\t\n\u{b}\u{c}\r\u{1b} \"/\\""#,
        ),
        (
            r#""\N\_\L\P\x41\u00e9\U0001F600\ud83d\ude00""#,
            "\"\\u{85}\\u{a0}\\u{2028}\\u{2029}Aé😀😀\"",
        ),
        (r#""\ud83d""#, "1:2 invalid escape sequence"),
        (r#""\ud83dx""#, "1:2 invalid escape sequence"),
        (r#""\q""#, "1:2 invalid escape sequence"),
        (r#""\x4""#, "1:2 invalid escape sequence"),
        (r"'\n'", r#""\\n""#),
    ]);
}

// Only the words and the numbers of the core schema are not strings.
#[test]
fn plain_scalars_of_yaml_1_2() {
    let cases = [
        ("~", "null"),
        ("Null", "null"),
        ("nULL", r#""nULL""#),
        ("True", "true"),
        ("FALSE", "false"),
        ("yes", r#""yes""#),
        ("off", r#""off""#),
        ("012", "12"),
        ("+1", "1"),
        ("0o17", "15"),
        ("0xfF", "255"),
        ("-0x1", r#""-0x1""#),
        ("0b1", r#""0b1""#),
        ("1_000", r#""1_000""#),
        ("1:30", r#""1:30""#),
        ("1.", "1.0"),
        ("-.5E+2", "-50.0"),
        (".", r#"".""#),
        ("1e", r#""1e""#),
        ("1.2.3", r#""1.2.3""#),
        (".inf", "inf"),
        ("-.INF", "-inf"),
        (".nan", "NaN"),
        ("inf", r#""inf""#),
        ("2026-12-25", r#""2026-12-25""#),
        ("-9223372036854775808", "-9223372036854775808"),
        (
            "9223372036854775808",
            "1:1 integer `9223372036854775808` is out of range",
        ),
        (
            "0x8000000000000000",
            "1:1 integer `0x8000000000000000` is out of range",
        ),
        ("1e400", "1:1 float `1e400` is out of range"),
        ("\"1\"", r#""1""#),
    ];
    check(&cases);
}

#[test]
fn words_of_yaml_1_1() {
    for (source, expected) in [
        ("[yes, On, OFF, no]", "~[true, true, false, false]"),
        (
            "[y, N, yES, 012, 1:30]",
            r#"~["y", "N", "yES", 12, "1:30"]"#,
        ),
        ("'no'", r#""no""#),
        ("on: push", r#"{on: "push"}"#),
    ] {
        assert_eq!(read(source, Version::V1_1), expected, "{source:?}");
    }
}

// A scalar key is the text as it was written, whatever it would be as a value.
#[test]
fn keys_have_no_type() {
    check(&[
        (
            "8080: a\ntrue: b\n~: c\n0x1: d\n",
            r#"{8080: "a", true: "b", ~: "c", 0x1: "d"}"#,
        ),
        ("99999999999999999999: a", r#"{99999999999999999999: "a"}"#),
        ("&k 1: *k\n*k : 2", "2:1 key `1` is already defined"),
        ("- &k 1\n- *k : 2\n", "[1, {1: 2}]"),
        ("? |\n  a\n: 1", "{a\n: 1}"),
        ("[a]: 1", "1:1 a mapping key must be a scalar"),
        ("? - a\n: 1", "1:3 a mapping key must be a scalar"),
        ("{{a: 1}: 2}", "1:2 a mapping key must be a scalar"),
        ("a: 1\nb: 2\n'a': 3", "3:1 key `a` is already defined"),
        ("{a, a}", "1:5 key `a` is already defined"),
    ]);
}

#[test]
fn tags() {
    check(&[
        (
            "[!!str 1, ! 2, !!int '3', !!float 4, !!bool \"true\", !!null '']",
            r#"~["1", "2", 3, 4.0, true, null]"#,
        ),
        (
            "a: !!map\n  b: !!seq\n  - !<tag:yaml.org,2002:str> 1\n",
            r#"{a: {b: ["1"]}}"#,
        ),
        ("%TAG !y! tag:yaml.org,2002:\n---\n!y!str 1", r#""1""#),
        ("!!float 99999999999999999999", "1e20"),
        ("!!int 1: a", r#"{1: "a"}"#),
        ("!!int x: 1", "1:7 `x` does not fit the tag `!!int`"),
        ("%TAG !a_b! x\n---\n1", "1:1 invalid `%TAG` directive"),
        ("a: !<x", "1:7 expected `>` at the end of the tag"),
        ("!!int x", "1:7 `x` does not fit the tag `!!int`"),
        ("!!map [a]", "1:1 the tag `!!map` is not for a sequence"),
        ("!!seq a", "1:7 `a` does not fit the tag `!!seq`"),
        ("!!map a: 1", "1:1 the tag `!!map` is not for a scalar"),
        ("a: !Ref b", "1:4 unsupported tag `!Ref`"),
        ("!!binary aGk=", "1:1 unsupported tag `!!binary`"),
        ("!e!x a", "1:1 unknown tag handle `!e!`"),
        ("!!str !!int 1", "1:7 a node cannot have two tags"),
    ]);
}

// An alias is the node of the last anchor of the name before it, in the same document.
#[test]
fn aliases() {
    check(&[
        ("a: &x [1]\nb: *x\n", "{a: ~[1], b: ~[1]}"),
        ("- &x 1\n- &x 2\n- *x\n", "[1, 2, 2]"),
        ("&m\nk: &v\n  l: 1\nn: *v\n", "{k: {l: 1}, n: {l: 1}}"),
        ("&x a: 1\nb: *x", r#"{a: 1, b: "a"}"#),
        ("- &x\n- *x\n", "[null, null]"),
        ("- &x [&x b]\n- *x\n", r#"[~["b"], "b"]"#),
        ("&x\n&x k: *x\n", r#"{k: "k"}"#),
        ("*x", "1:1 unknown anchor `x`"),
        ("&x a\n---\n*x", "3:1 unknown anchor `x`"),
        (
            "&x\n- *x",
            "2:3 alias `x` refers to a node that contains it",
        ),
        (
            "- &x a\n- &y *x",
            "2:3 an alias cannot have a tag or an anchor",
        ),
    ]);
}

// The pairs of `<<` come where it stands; the keys of the mapping itself win, and so does the
// first of two merged mappings.
#[test]
fn merge_keys() {
    check(&[
        (
            "b: &b {x: 1, y: 2}\nm:\n  z: 0\n  <<: *b\n  y: 3\n",
            "{b: ~{x: 1, y: 2}, m: {z: 0, x: 1, y: 3}}",
        ),
        ("<<: [{a: 1}, {a: 2, b: 3}]", "{a: 1, b: 3}"),
        ("{<<: {<<: {a: 1}, b: 2}}", "~{a: 1, b: 2}"),
        (
            "b: &b {x: 1}\nm:\n  '<<': 2\n  <<: *b\n",
            "{b: ~{x: 1}, m: {<<: 2, x: 1}}",
        ),
        ("{<<: {x: 1}, '<<': 2}", "~{x: 1, <<: 2}"),
        ("'<<': 1", "{<<: 1}"),
        (
            "<<: 1",
            "1:1 the value of `<<` must be a mapping or a sequence of mappings",
        ),
        (
            "<<: [{a: 1}, 2]",
            "1:1 the value of `<<` must be a mapping or a sequence of mappings",
        ),
        ("<<: {a: 1}\n<<: {b: 1}", "2:1 key `<<` is already defined"),
    ]);
}

#[test]
fn documents() {
    check(&[
        ("", ""),
        ("# only a comment\n", ""),
        ("\u{feff}a: 1", "{a: 1}"),
        ("---\n---\na\n...\nb\n", r#"null | "a" | "b""#),
        (
            "%YAML 1.2\n---\na\n...\n%YAML 1.1 # x\n%OTHER\n--- b\n",
            r#""a" | "b""#,
        ),
        ("%YAML 2.0\n---\na", "1:1 invalid `%YAML` directive"),
        ("%YAML 1.2\na", "2:1 expected `---` after the directives"),
        ("[a]\nb", "2:1 expected the end of the document"),
        ("--- a: 1", "1:6 a block mapping cannot start here"),
    ]);
    let one = |source| parse(source, Version::V1_2).map(|node| show(&node));
    assert_eq!(one(" # nothing\n"), Ok("null".into()));
    assert_eq!(one("--- 1\n...\n"), Ok("1".into()));
    let two = one("1\n---\n2").unwrap_err();
    assert_eq!(
        two.to_string(),
        "expected one document but found another at line 2, column 1"
    );
}

#[test]
fn errors() {
    check(&[
        ("a: b: c", "1:5 a block mapping cannot start here"),
        ("a: - b", "1:4 a block sequence cannot start here"),
        ("a:\n\tb: 1", "2:2 tabs cannot be used for indentation"),
        ("a: 1\n\tb: 1", "2:2 tabs cannot be used for indentation"),
        (
            "a:\n  - 1\n\t- 2",
            "3:2 tabs cannot be used for indentation",
        ),
        ("-\t- a", "1:3 tabs cannot be used for indentation"),
        (
            "a: 1\n  b: 2",
            "2:3 a key cannot be on a line that goes on with the value above",
        ),
        (
            "a: 'x'\n  b: 2",
            "2:3 the line is indented more than the collection it is in",
        ),
        (
            "a:\n    b: 1\n  c: 2",
            "3:3 the line is indented more than the collection it is in",
        ),
        ("a: 1\nb", "2:1 expected a key and `:`"),
        (
            "a: 1\n- b",
            "2:1 expected a key but found an entry of a sequence",
        ),
        ("a: 'x' y", "1:8 expected the end of the line"),
        ("é: 'x", "1:4 unterminated quoted scalar"),
        (
            "a: \"x\ny\"",
            "2:1 the line of the quoted scalar is not indented enough",
        ),
        (
            "a: [1,\n2]",
            "2:1 the line of the flow collection is not indented enough",
        ),
        ("[1, 2", "1:1 unterminated flow collection"),
        ("[1 2, , 3]", "1:7 expected an entry before `,`"),
        ("[1}", "1:3 expected `,` or `]` in a flow sequence"),
        ("{'a' 'b'}", "1:6 expected `,` or `}` in a flow mapping"),
        (
            "[a\n: b]",
            "1:2 a key in a flow sequence must be on one line",
        ),
        ("&", "1:1 expected a name after `&` or `*`"),
        (
            "a: &x[1]",
            "1:6 expected a space after the tag or the anchor",
        ),
        ("&a &b c", "1:4 a node cannot have two anchors"),
        ("a: \"\\", "1:5 unterminated escape sequence"),
        ("@a", "1:1 a plain scalar cannot start with `@`"),
        ("%a", "1:3 expected `---` after the directives"),
        ("a: |x\n  b", "1:5 invalid header of a block scalar"),
        (
            "a: |\n    \n  b",
            "2:5 an empty line is indented more than the first line of the block scalar",
        ),
        ("a: \u{1}", "1:4 control character U+0001"),
    ]);
}

// Nested collections are kept on a stack: 512 levels are read, one more is an error, and a very
// deep input ends without using up the stack. An alias adds the levels of its node.
#[test]
fn nesting_is_limited() {
    let deep = |open: &str, close: &str, levels: usize| {
        let source = format!("{}1{}", open.repeat(levels), close.repeat(levels));
        parse(&source, Version::V1_2).err().map(|e| e.message)
    };
    let error = Some(format!("maximum nesting depth of {MAX_DEPTH} exceeded"));
    for (open, close) in [("[", "]"), ("{a: ", "}"), ("- ", "")] {
        assert_eq!(deep(open, close, MAX_DEPTH), None, "{open}");
        assert_eq!(deep(open, close, MAX_DEPTH + 1), error, "{open}");
        assert_eq!(deep(open, close, 100_000), error, "{open}");
    }
    let alias = |levels: usize| {
        let node = format!("{}{}", "[".repeat(levels), "]".repeat(levels));
        let source = format!("- &a {node}\n- [*a]\n");
        parse(&source, Version::V1_2).err().map(|e| e.message)
    };
    assert_eq!(alias(MAX_DEPTH - 2), None);
    assert_eq!(alias(MAX_DEPTH - 1), error);
}

// Aliases of aliases grow by their product: the count stops them before a tree is made of them,
// the merged ones included. Sharing keeps what is read small.
#[test]
fn aliases_are_counted() {
    let mut source = String::from("- &a0 [x, x, x, x, x, x, x, x, x]\n");
    for i in 1..10 {
        let last = i - 1;
        let aliases = vec![format!("*a{last}"); 9].join(", ");
        source.push_str(&format!("- &a{i} [{aliases}]\n"));
    }
    let error = parse(&source, Version::V1_2).unwrap_err();
    let message = format!("more than {MAX_NODES} nodes, aliases counted as copies");
    assert_eq!((error.message, error.line), (message.clone(), 7));

    let pairs: String = (0..999).map(|i| format!("k{i}: v, ")).collect();
    let merged = |times: usize| {
        let aliases = "*b, ".repeat(times);
        let source = format!("b: &b {{{pairs}}}\nm: {{<<: [{aliases}]}}\n");
        parse(&source, Version::V1_2).err().map(|e| e.message)
    };
    assert_eq!(merged(998), None);
    assert_eq!(merged(1000), Some(message));
}

#[test]
fn an_alias_shares_its_node() {
    let root = parse("[&a [x], *a]", Version::V1_2).expect("the source is YAML");
    let Value::Sequence(items) = &root.value else {
        panic!("the root is a sequence");
    };
    assert!(Rc::ptr_eq(&items[0], &items[1]));
}

// Every part of an input is read or refused, but never a panic.
#[test]
fn cut_inputs_do_not_panic() {
    let source = "%TAG !y! tag:yaml.org,2002:\n--- &r\na: &x !!str 'é'''\n? |2-\n    b\n: >+\n  c\n\
        \n- d\n<<: {\"e\\u00e9\\\n f\": [*x, g: h, ? i], j: 0x1}\r\n...\n";
    let cuts: Vec<usize> = (0..=source.len())
        .filter(|&i| source.is_char_boundary(i))
        .collect();
    for &from in &cuts {
        for &to in cuts.iter().filter(|&&to| to >= from) {
            let _ = parse_all(&source[from..to], Version::V1_1);
        }
    }
}
