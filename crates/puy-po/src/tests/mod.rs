use super::*;

const EXAMPLE: &str = concat!(
    "\u{feff}# Catalog\r\n",
    "msgid \"\"\r\n",
    "msgstr \"\"\r\n",
    "\"Content-Type: text/plain; charset=uTf-8\\n\"\r\n",
    "\"Language: pl\\n\"\r\n",
    "\"Plural-Forms: nplurals=3; plural=n == 1 ? 0 : n == 2 ? 1 : 2;\\n\"\r\n",
    "\r\n",
    "# Old translator comment\r\n",
    "#~ msgid \"old\"\r\n",
    "#~ skipped even when it is not valid PO\r\n",
    "\r\n",
    "# Translator note\r\n",
    "#. Extracted note\r\n",
    "#: src/one.pas:3 src/two.pas:5\r\n",
    "#, c-format, custom-format\r\n",
    "#| msgid \"before\"\r\n",
    "#| \" and after\"\r\n",
    "msgctxt \"Unit.\" \"Files\"\r\n",
    "msgid \"one\"\r\n",
    "  \" file\" \"!\"\r\n",
    "msgid_plural \"many files!\"\r\n",
    "msgstr[0] \"jeden\"\r\n",
    "msgstr[2] \"wiele\"\r\n",
    "msgstr[1] \"dwa\"\r\n",
    "\r\n",
    "msgid \"one file!\"\r\n",
    "msgstr \"pojedynczy\""
);

fn catalog(input: &str) -> Catalog {
    Catalog::parse(input).expect("the test catalog should be valid")
}

fn with_plural(count: usize, expression: &str) -> String {
    format!("msgid \"\"\nmsgstr \"Plural-Forms: nplurals={count}; plural={expression};\\n\"\n")
}

fn assert_error(input: &str, expected: PoErrorKind) -> PoError {
    let error = Catalog::parse(input).expect_err("the test catalog should be invalid");
    assert_eq!(error.kind, expected);
    error
}

// Exercise multiline PO, CRLF, BOM, plural form order and all active comment markers.
#[test]
fn parses_message_fields_and_comments() {
    let catalog = catalog(EXAMPLE);
    assert_eq!(catalog.entries().len(), 3);
    let entry = &catalog.entries()[1];
    assert_eq!(entry.line, 18);
    assert_eq!(entry.context.as_deref(), Some("Unit.Files"));
    assert_eq!(entry.msgid, "one file!");
    assert_eq!(entry.msgid_plural.as_deref(), Some("many files!"));
    assert_eq!(
        entry.comments,
        [
            Comment::Translator("Translator note".into()),
            Comment::Extracted("Extracted note".into()),
            Comment::Reference("src/one.pas:3 src/two.pas:5".into()),
            Comment::Flags(vec!["c-format".into(), "custom-format".into()]),
            Comment::Previous("msgid \"before\"".into()),
            Comment::Previous("\" and after\"".into()),
        ],
    );
    assert_eq!(catalog.lookup(None, "one file!"), Some("pojedynczy"));
    assert_eq!(
        catalog.lookup_plural(Some("Unit.Files"), "one file!", "many files!", 2),
        Some("dwa"),
    );
    assert_eq!(
        catalog.lookup_plural(Some("Unit.Files"), "one file!", "different", 2),
        None,
    );
    assert_eq!(catalog.lookup(Some("unit.files"), "one file!"), None);
    assert_eq!(catalog.lookup(None, "old"), None);
}

// Preserve the decoded value of every supported escape.
#[test]
fn decodes_supported_escapes() {
    let catalog = catalog(
        r#"msgid "escapes"
msgstr "日\n\t\r\"\\本""#,
    );
    assert_eq!(catalog.lookup(None, "escapes"), Some("日\n\t\r\"\\本"));
}

// Reject additional escape forms at their Unicode source column.
#[test]
fn rejects_unsupported_escapes_at_unicode_column() {
    let input = "msgid \"hi\"\n  msgstr \"界\\a\"";
    let error = assert_error(input, PoErrorKind::InvalidEscape);
    assert_eq!((error.line, error.column), (2, 12));
    assert_eq!(error.to_string(), "2:12: invalid PO string escape");
    for escape in ["\\0", "\\x80", "\\v", "\\?", "\\'"] {
        assert_error(
            &format!("msgid \"x\"\nmsgstr \"{escape}\""),
            PoErrorKind::InvalidEscape,
        );
    }
}

// Enforce the entry grammar before exposing anything through lookup.
#[test]
fn rejects_incomplete_or_mixed_fields() {
    for input in [
        "msgctxt \"x\"\nmsgstr \"x\"",
        "msgid \"x\"",
        "msgid \"x\"\nmsgstr[0] \"x\"",
        "msgid \"x\"\nmsgid_plural \"xs\"\nmsgstr \"x\"",
        "msgid \"x\"\nmsgid_plural \"xs\"\nmsgstr[0] \"x\"\nmsgstr[0] \"y\"",
        "msgid \"x\"\nmsgid_plural \"xs\"\nmsgstr[16] \"x\"",
        "msgid \"x\"\nmsgstr \"a\"\nmsgstr \"b\"",
        "\"orphan continuation\"",
    ] {
        assert_error(input, PoErrorKind::InvalidEntry);
    }
    let error = assert_error("msgid \"界", PoErrorKind::UnterminatedString);
    assert_eq!((error.line, error.column), (1, 9));
    assert_error("msgid \"abc\"\nmsgstr", PoErrorKind::ExpectedString);
}

// Parsed metadata drives plural lookup. The header itself is never a translation.
#[test]
fn reads_language_and_plural_header() {
    let catalog = catalog(EXAMPLE);
    let header = catalog.header();
    assert_eq!(header.language(), Some("pl"));
    assert_eq!(header.nplurals(), 3);
    assert_eq!(header.plural_expression(), "n == 1 ? 0 : n == 2 ? 1 : 2");
    assert!(!header.uses_default_plural_forms());
    assert_eq!(catalog.lookup(None, ""), None);
}

// The absent plural rule uses the English default and records that choice.
#[test]
fn defaults_missing_plural_header() {
    for source in [
        "msgid \"a\"\nmsgstr \"b\"",
        "msgid \"\"\nmsgstr \"Language: en\\n\"",
    ] {
        let catalog = catalog(source);
        assert!(catalog.header().uses_default_plural_forms());
        assert_eq!(catalog.header().nplurals(), 2);
        assert_eq!(catalog.header().plural_expression(), "(n != 1)");
        assert_eq!([catalog.plural_index(1), catalog.plural_index(2)], [0, 1]);
    }
}

// Charset errors refer to the location within the original source, including concatenated strings.
#[test]
fn rejects_declared_non_utf8_charset() {
    let source = "msgid \"\"\nmsgstr \"\"\n  \"X-日本: value\\n\" \"Content-Type: text/plain; charset=Latin-1\\n\"";
    let error = assert_error(source, PoErrorKind::UnsupportedCharset);
    assert_eq!((error.line, error.column), (3, 54));
    let input = r#"msgid ""
msgstr "Content-Type: text/plain; Charset=\"UTF-8\"\n""#;
    assert!(Catalog::parse(input).is_ok());
}

// A decoded expression may span PO literals, so report errors in the physical source.
#[test]
fn maps_plural_expression_error_to_continuation() {
    let source = concat!(
        "msgid \"\"\nmsgstr \"\"\n",
        "\"Plural-Forms: nplurals=2; plural=n \"\n",
        "  \"+ 界;\\n\"",
    );
    let error = assert_error(source, PoErrorKind::InvalidPluralExpression);
    assert_eq!((error.line, error.column), (4, 6));
}

// An untranslated form must not hide other forms of the same plural entry.
#[test]
fn skips_fuzzy_and_empty_translations() {
    let catalog = catalog(concat!(
        "#, c-format\n#, fuzzy\n",
        "msgid \"review\"\nmsgstr \"old\"\n",
        "msgid \"empty\"\nmsgstr \"\"\n",
        "msgid \"one\"\nmsgid_plural \"many\"\nmsgstr[0] \"\"\nmsgstr[1] \"translated\"\n",
        "#, fuzzy\n",
        "msgid \"fuzzy one\"\nmsgid_plural \"fuzzy many\"\nmsgstr[1] \"reviewed later\"\n",
        "msgid \"sparse\"\nmsgid_plural \"sparse plural\"\nmsgstr[1] \"present\"\n",
        "msgctxt \"\"\nmsgid \"empty\"\nmsgstr \"with empty context\"",
    ));
    assert!(catalog.entries()[0].is_fuzzy());
    assert_eq!(catalog.lookup(None, "review"), None);
    assert_eq!(catalog.lookup(None, "empty"), None);
    assert_eq!(
        catalog.lookup(Some(""), "empty"),
        Some("with empty context")
    );
    assert_eq!(catalog.lookup(None, "one"), None);
    assert_eq!(catalog.lookup_plural(None, "one", "many", 1), None);
    assert_eq!(
        catalog.lookup_plural(None, "one", "many", 2),
        Some("translated")
    );
    assert_eq!(
        catalog.lookup_plural(None, "fuzzy one", "fuzzy many", 2),
        None
    );
    assert_eq!(
        catalog.lookup_plural(None, "sparse", "sparse plural", 1),
        None
    );
    assert_eq!(
        catalog.lookup_plural(None, "sparse", "sparse plural", 2),
        Some("present")
    );
}

// The singular ID identifies the entry even if the second original message differs.
#[test]
fn rejects_duplicate_context_and_id() {
    let source = concat!(
        "msgctxt \"c\"\nmsgid \"same\"\nmsgstr \"translation\"\n",
        "\nmsgctxt \"c\"\n  msgid \"same\"\nmsgid_plural \"another\"\nmsgstr[0] \"translation\"",
    );
    let error = assert_error(source, PoErrorKind::DuplicateKey);
    assert_eq!((error.line, error.column), (6, 3));
}

// Accept the specified input-size boundary and reject a byte more.
#[test]
fn limits_input_bytes() {
    let mut source = " ".repeat(MAX_INPUT_BYTES);
    assert!(Catalog::parse(&source).is_ok());
    source.push(' ');
    assert_error(&source, PoErrorKind::InputTooLarge);
}

// The string byte limit applies to the joined and decoded text.
#[test]
fn limits_concatenated_string_bytes() {
    let half = "é".repeat(MAX_STRING_BYTES / 4);
    let mut source = format!("msgid \"x\"\nmsgstr \"{half}\"\n\"{half}\"");
    assert_eq!(
        catalog(&source).lookup(None, "x").map(str::len),
        Some(MAX_STRING_BYTES)
    );
    source.push_str("\n\"a\"");
    let error = assert_error(&source, PoErrorKind::StringTooLong);
    assert_eq!((error.line, error.column), (4, 2));
}

// Enforce the range of the declared number of plural forms.
#[test]
fn limits_plural_form_count() {
    for count in [1, 16] {
        assert_eq!(catalog(&with_plural(count, "0")).header().nplurals(), count);
    }
    for count in [0, 17] {
        assert_error(&with_plural(count, "0"), PoErrorKind::InvalidPluralForms);
    }
}

// Count expression characters and syntactic nesting independently.
#[test]
fn limits_plural_expression_length_and_nesting() {
    let expression = format!("n{}+1", " ".repeat(253));
    assert!(Catalog::parse(&with_plural(2, &expression)).is_ok());
    let expression = format!("n{}+1", " ".repeat(254));
    assert_error(
        &with_plural(2, &expression),
        PoErrorKind::PluralExpressionTooLong,
    );
    for (depth, expected) in [(32, None), (33, Some(PoErrorKind::PluralExpressionTooDeep))] {
        let grouping = format!("{}n{}", "(".repeat(depth), ")".repeat(depth));
        let prefix = format!("{}n", "!".repeat(depth));
        let conditional = format!("{}0", "n?1:".repeat(depth));
        for expression in [grouping, prefix, conditional] {
            assert_eq!(
                Catalog::parse(&with_plural(2, &expression))
                    .err()
                    .map(|e| e.kind),
                expected
            );
        }
    }
}

// These standard gettext rules exercise one, two, three and six plural forms.
#[test]
fn evaluates_plural_rules_for_six_languages() {
    let numbers = [0, 1, 2, 5, 11, 21, 22, 101, 111, 1000];
    let cases = [
        ("English", 2, "(n != 1)", [1, 0, 1, 1, 1, 1, 1, 1, 1, 1]),
        ("French", 2, "(n > 1)", [0, 0, 1, 1, 1, 1, 1, 1, 1, 1]),
        ("Japanese", 1, "0", [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
        (
            "Russian",
            3,
            "n%10==1 && n%100!=11 ? 0 : n%10>=2 && n%10<=4 && (n%100<12 || n%100>14) ? 1 : 2",
            [2, 0, 1, 2, 2, 0, 1, 0, 2, 2],
        ),
        (
            "Polish",
            3,
            "n==1 ? 0 : n%10>=2 && n%10<=4 && (n%100<12 || n%100>14) ? 1 : 2",
            [2, 0, 1, 2, 2, 2, 1, 2, 2, 2],
        ),
        (
            "Arabic",
            6,
            "n==0 ? 0 : n==1 ? 1 : n==2 ? 2 : n%100>=3 && n%100<=10 ? 3 : n%100>=11 ? 4 : 5",
            [0, 1, 2, 3, 4, 4, 4, 5, 4, 5],
        ),
    ];
    for (language, count, expression, indices) in cases {
        let catalog = catalog(&with_plural(count, expression));
        for (number, expected) in numbers.into_iter().zip(indices) {
            assert_eq!(
                catalog.plural_index(number),
                expected,
                "{language}, n={number}"
            );
        }
    }
}

// Exercise C precedence, left-associative arithmetic and short-circuit evaluation.
#[test]
fn evaluates_precedence_and_short_circuiting() {
    let cases = [
        ("10 - 3 - 2", 5),
        ("12 / 3 % 3", 1),
        ("2 + 3 * 4", 14),
        ("5 > 4 == 1", 1),
        ("2 * -(-3)", 6),
        ("!!5 + (5 && 3)", 2),
        ("1 || 0 && 0", 1),
        ("1 || 1/0", 1),
        ("(0 && 1%0) + 1", 1),
        ("n ? 2 : n ? 1/0 : 3", 3),
        ("1 ? 0 ? 2 : 3 : 4", 3),
        ("-9223372036854775808 / -1 == -9223372036854775808", 1),
        ("9223372036854775807 + 1 < 0", 1),
        ("-9223372036854775808 % -1 == 0", 1),
    ];
    for (expression, expected) in cases {
        assert_eq!(
            catalog(&with_plural(16, expression)).plural_index(0),
            expected,
            "{expression}"
        );
    }
}

// Evaluated bad arithmetic and unusable form indices fall back to form zero.
#[test]
fn falls_back_to_zero_for_invalid_results() {
    for expression in ["2 + 1 / 0", "2 + 1 % 0", "-1", "16", "9223372036854775807"] {
        assert_eq!(
            catalog(&with_plural(16, expression)).plural_index(0),
            0,
            "{expression}"
        );
    }
}

// Reparse equivalent contents after writing while preserving message and comment order.
#[test]
fn writes_round_trip_catalog() {
    let original = format!("{EXAMPLE}\n\n# Trailing translator comment\n");
    let before = catalog(&original);
    let output = before.to_po();
    assert_eq!(before, catalog(&output));
    assert!(!output.contains("#~"));
    assert!(output.contains("#| msgid \"before\"\n#| \" and after\"\n"));
}

// A catalog at the input byte limit must still fit after escaping and adding separators.
#[test]
fn writes_catalog_at_input_limit() {
    use std::fmt::Write;

    let mut source = String::with_capacity(MAX_INPUT_BYTES);
    let value = "\t".repeat(MAX_STRING_BYTES);
    for number in 0..15 {
        writeln!(source, "msgid\"{number}\"\nmsgstr\"{value}\"")
            .expect("writing to String is infallible");
    }
    source.push_str("# .translator\n#. extracted\n#,fuzzy,c-format\nmsgid\"last\"\nmsgstr\"");
    source.push_str(&value[..MAX_INPUT_BYTES - source.len() - 1]);
    source.push('"');

    let before = catalog(&source);
    let written = before.to_po();
    assert!(written.len() <= MAX_INPUT_BYTES);
    assert!(before == catalog(&written));
}

// Use the same xorshift64* generator, default seed and case count as the HTTP checks.
#[test]
fn parses_seeded_mutations_without_panicking() {
    let seeds = [
        EXAMPLE.as_bytes(),
        b"msgid \"one\"\nmsgid_plural \"many\"\nmsgstr[0] \"one\"\nmsgstr[1] \"many\"",
    ];
    let mut state = 1u64;
    let mut index = |count: usize| {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        (state.wrapping_mul(0x2545_f491_4f6c_dd1d) % count as u64) as usize
    };
    for iteration in 0..1_000 {
        let mut input = seeds[index(seeds.len())].to_vec();
        for _ in 0..=index(8) {
            match index(3) {
                0 if !input.is_empty() => {
                    let at = index(input.len());
                    input[at] = index(256) as u8;
                }
                1 if !input.is_empty() => {
                    input.remove(index(input.len()));
                }
                _ => input.insert(index(input.len() + 1), index(256) as u8),
            }
        }
        // The PO API accepts UTF-8. Replacement also exercises non-ASCII error positions.
        let source = String::from_utf8_lossy(&input);
        if let Ok(before) = Catalog::parse(&source) {
            let _ = before.plural_index(i64::MIN);
            let _ = before.plural_index(i64::MAX);
            let written = before.to_po();
            assert_eq!(
                Catalog::parse(&written),
                Ok(before),
                "seed 1, iteration {iteration}"
            );
            assert!(
                written.len() <= MAX_INPUT_BYTES,
                "seed 1, iteration {iteration}"
            );
        }
    }
}

// Obsolete entries (`#~`) are kept apart from the messages with their comments and previous
// texts, never looked up, and written back after the messages.
#[test]
fn keeps_obsolete_entries_apart() {
    let input = concat!(
        "msgid \"live\"\n",
        "msgstr \"vivant\"\n",
        "\n",
        "# Kept for later\n",
        "#, fuzzy\n",
        "#~| msgid \"older\"\n",
        "#~ msgctxt \"Unit.SOld\"\n",
        "#~ msgid \"old\"\n",
        "#~ msgstr \"vieux\"\n",
        "#~ msgid \"gone\"\n",
        "#~ msgid_plural \"gones\"\n",
        "#~ msgstr[0] \"parti\"\n",
        "#~ msgstr[1] \"partis\"\n",
    );
    let catalog = catalog(input);
    assert_eq!(catalog.entries().len(), 1);
    let obsolete = catalog.obsolete();
    assert_eq!(obsolete.len(), 2);
    assert_eq!(obsolete[0].context.as_deref(), Some("Unit.SOld"));
    assert_eq!(obsolete[0].line, 7);
    assert!(obsolete[0].is_fuzzy());
    assert_eq!(
        obsolete[0].comments,
        [
            Comment::Translator("Kept for later".into()),
            Comment::Flags(vec!["fuzzy".into()]),
            Comment::Previous("msgid \"older\"".into()),
        ]
    );
    assert_eq!(obsolete[1].msgid_plural.as_deref(), Some("gones"));
    assert_eq!(catalog.lookup(Some("Unit.SOld"), "old"), None);
    let written = catalog.to_po();
    assert_eq!(
        written,
        concat!(
            "msgid \"live\"\n",
            "msgstr \"vivant\"\n",
            "\n",
            "# Kept for later\n",
            "#, fuzzy\n",
            "#~| msgid \"older\"\n",
            "#~ msgctxt \"Unit.SOld\"\n",
            "#~ msgid \"old\"\n",
            "#~ msgstr \"vieux\"\n",
            "\n",
            "#~ msgid \"gone\"\n",
            "#~ msgid_plural \"gones\"\n",
            "#~ msgstr[0] \"parti\"\n",
            "#~ msgstr[1] \"partis\"\n",
        )
    );
    assert_eq!(Catalog::parse(&written).unwrap(), catalog);
}

// An obsolete block that is not valid PO is dropped up to the next line that is not obsolete,
// without failing the catalog, and the obsolete entries after it are still read.
#[test]
fn drops_invalid_obsolete_blocks() {
    let input = concat!(
        "#~ msgid \"broken\"\n",
        "#~ msgstr \"x\" junk\n",
        "#~ msgid \"also dropped\"\n",
        "#~ msgstr \"y\"\n",
        "\n",
        "#~ msgid \"kept\"\n",
        "#~ msgstr \"z\"\n",
        "#~ msgid \"no translation\"\n",
    );
    let catalog = catalog(input);
    let ids: Vec<&str> = catalog
        .obsolete()
        .iter()
        .map(|e| e.msgid.as_str())
        .collect();
    assert_eq!(ids, ["kept"]);
}

// A catalog built from entries is checked as parsed from its text, so a duplicate key fails.
#[test]
fn builds_catalog_from_entries() {
    let entry = |msgid: &str, text: &str| {
        Entry::new(
            None,
            msgid.into(),
            None,
            vec![Some(text.into())],
            Vec::new(),
        )
    };
    let built = Catalog::from_entries(vec![entry("a", "b")], vec![entry("c", "d")]).unwrap();
    assert_eq!(built.lookup(None, "a"), Some("b"));
    assert_eq!(built.obsolete()[0].msgid, "c");
    let error = Catalog::from_entries(vec![entry("a", "b"), entry("a", "c")], Vec::new())
        .expect_err("duplicate keys are refused");
    assert_eq!(error.kind, PoErrorKind::DuplicateKey);
    assert!(
        Entry::new(
            None,
            "x".into(),
            None,
            vec![None],
            vec![Comment::Flags(vec!["fuzzy".into()])]
        )
        .is_fuzzy()
    );
}

// `quote` escapes what a PO string escapes and nothing else.
#[test]
fn quotes_strings_with_escapes() {
    assert_eq!(quote("a\"b\\c\nd\te\rf é"), "\"a\\\"b\\\\c\\nd\\te\\rf é\"");
}

// A previous message (`#~|`) right after an obsolete entry, with no empty line between them,
// starts the next obsolete entry.
#[test]
fn obsolete_previous_message_starts_the_next_entry() {
    let catalog = catalog(concat!(
        "#~ msgid \"one\"\n",
        "#~ msgstr \"un\"\n",
        "#~| msgid \"too\"\n",
        "#~ msgid \"two\"\n",
        "#~ msgstr \"deux\"\n",
    ));
    let obsolete = catalog.obsolete();
    assert_eq!(obsolete.len(), 2);
    assert!(obsolete[0].comments.is_empty());
    assert_eq!(
        obsolete[1].comments,
        [Comment::Previous("msgid \"too\"".into())]
    );
}
