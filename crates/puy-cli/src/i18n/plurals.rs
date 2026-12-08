//! The `Plural-Forms` that `puy i18n init` writes (`docs/spec/i18n.md` 4; `docs/design/i18n.md`
//! 4.4). The rules follow the CLDR plural categories of whole numbers, in the CLDR order of the
//! categories (zero, one, two, few, many, other), written as gettext expressions. The category
//! for large round numbers that some languages use (`many` of 1000000 in French, Spanish,
//! Italian, Portuguese and Catalan) is left out, as gettext catalogs for them usually do.

// Derived from the plural rules of the Unicode Common Locale Data Repository (CLDR),
// under the Unicode License V3:
//
// UNICODE LICENSE V3
//
// COPYRIGHT AND PERMISSION NOTICE
//
// Copyright © 1991-2026 Unicode, Inc.
//
// NOTICE TO USER: Carefully read the following legal agreement. BY
// DOWNLOADING, INSTALLING, COPYING OR OTHERWISE USING DATA FILES, AND/OR
// SOFTWARE, YOU UNEQUIVOCALLY ACCEPT, AND AGREE TO BE BOUND BY, ALL OF THE
// TERMS AND CONDITIONS OF THIS AGREEMENT. IF YOU DO NOT AGREE, DO NOT
// DOWNLOAD, INSTALL, COPY, DISTRIBUTE OR USE THE DATA FILES OR SOFTWARE.
//
// Permission is hereby granted, free of charge, to any person obtaining a
// copy of data files and any associated documentation (the "Data Files") or
// software and any associated documentation (the "Software") to deal in the
// Data Files or Software without restriction, including without limitation
// the rights to use, copy, modify, merge, publish, distribute, and/or sell
// copies of the Data Files or Software, and to permit persons to whom the
// Data Files or Software are furnished to do so, provided that either (a)
// this copyright and permission notice appear with all copies of the Data
// Files or Software, or (b) this copyright and permission notice appear in
// associated Documentation.
//
// THE DATA FILES AND SOFTWARE ARE PROVIDED "AS IS", WITHOUT WARRANTY OF ANY
// KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
// MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT OF
// THIRD PARTY RIGHTS.
//
// IN NO EVENT SHALL THE COPYRIGHT HOLDER OR HOLDERS INCLUDED IN THIS NOTICE
// BE LIABLE FOR ANY CLAIM, OR ANY SPECIAL INDIRECT OR CONSEQUENTIAL DAMAGES,
// OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS,
// WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION,
// ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THE DATA
// FILES OR SOFTWARE.
//
// Except as contained in this notice, the name of a copyright holder shall
// not be used in advertising or otherwise to promote the sale, use or other
// dealings in these Data Files or Software without prior written
// authorization of the copyright holder.

/// The rule of English, also used for a language not in the table.
pub(super) const ENGLISH: &str = "nplurals=2; plural=(n != 1);";

const ONE_FORM: &str = "nplurals=1; plural=0;";
const ZERO_AND_ONE: &str = "nplurals=2; plural=(n > 1);";
const EAST_SLAVIC: &str = "nplurals=3; plural=(n%10==1 && n%100!=11 ? 0 : n%10>=2 && n%10<=4 && (n%100<12 || n%100>14) ? 1 : 2);";

/// (language tag, rule), the tags in lowercase with `-`.
const TABLE: &[(&str, &str)] = &[
    ("af", ENGLISH),
    (
        "ar",
        "nplurals=6; plural=(n==0 ? 0 : n==1 ? 1 : n==2 ? 2 : n%100>=3 && n%100<=10 ? 3 : n%100>=11 ? 4 : 5);",
    ),
    ("be", EAST_SLAVIC),
    ("bg", ENGLISH),
    ("bn", ZERO_AND_ONE),
    ("bs", EAST_SLAVIC),
    ("ca", ENGLISH),
    (
        "cs",
        "nplurals=3; plural=(n==1 ? 0 : n>=2 && n<=4 ? 1 : 2);",
    ),
    (
        "cy",
        "nplurals=6; plural=(n==0 ? 0 : n==1 ? 1 : n==2 ? 2 : n==3 ? 3 : n==6 ? 4 : 5);",
    ),
    ("da", ENGLISH),
    ("de", ENGLISH),
    ("el", ENGLISH),
    ("en", ENGLISH),
    ("es", ENGLISH),
    ("et", ENGLISH),
    ("eu", ENGLISH),
    ("fa", ZERO_AND_ONE),
    ("fi", ENGLISH),
    ("fr", ZERO_AND_ONE),
    (
        "ga",
        "nplurals=5; plural=(n==1 ? 0 : n==2 ? 1 : n>=3 && n<=6 ? 2 : n>=7 && n<=10 ? 3 : 4);",
    ),
    ("gl", ENGLISH),
    ("he", "nplurals=3; plural=(n==1 ? 0 : n==2 ? 1 : 2);"),
    ("hi", ZERO_AND_ONE),
    ("hr", EAST_SLAVIC),
    ("hu", ENGLISH),
    ("id", ONE_FORM),
    ("is", "nplurals=2; plural=(n%10==1 && n%100!=11 ? 0 : 1);"),
    ("it", ENGLISH),
    ("ja", ONE_FORM),
    ("km", ONE_FORM),
    ("ko", ONE_FORM),
    ("lo", ONE_FORM),
    (
        "lt",
        "nplurals=3; plural=(n%10==1 && (n%100<11 || n%100>19) ? 0 : n%10>=2 && (n%100<11 || n%100>19) ? 1 : 2);",
    ),
    (
        "lv",
        "nplurals=3; plural=(n%10==0 || n%100>=11 && n%100<=19 ? 0 : n%10==1 ? 1 : 2);",
    ),
    ("mk", "nplurals=2; plural=(n%10==1 && n%100!=11 ? 0 : 1);"),
    ("ms", ONE_FORM),
    ("my", ONE_FORM),
    ("nb", ENGLISH),
    ("nl", ENGLISH),
    ("nn", ENGLISH),
    ("no", ENGLISH),
    (
        "pl",
        "nplurals=3; plural=(n==1 ? 0 : n%10>=2 && n%10<=4 && (n%100<12 || n%100>14) ? 1 : 2);",
    ),
    ("pt", ZERO_AND_ONE),
    ("pt-pt", ENGLISH),
    (
        "ro",
        "nplurals=3; plural=(n==1 ? 0 : n==0 || n%100>=2 && n%100<=19 ? 1 : 2);",
    ),
    ("ru", EAST_SLAVIC),
    (
        "sk",
        "nplurals=3; plural=(n==1 ? 0 : n>=2 && n<=4 ? 1 : 2);",
    ),
    (
        "sl",
        "nplurals=4; plural=(n%100==1 ? 0 : n%100==2 ? 1 : n%100==3 || n%100==4 ? 2 : 3);",
    ),
    ("sr", EAST_SLAVIC),
    ("sv", ENGLISH),
    ("sw", ENGLISH),
    ("th", ONE_FORM),
    ("tr", ENGLISH),
    ("uk", EAST_SLAVIC),
    ("vi", ONE_FORM),
    ("zh", ONE_FORM),
];

/// The rule for `tag`: the tag itself, then without its last part, one at a time (`pt-BR` ->
/// `pt`), with `_` read as `-` and ASCII case ignored. `None` for a language not in the table.
pub(super) fn rule(tag: &str) -> Option<&'static str> {
    let mut tag = tag.replace('_', "-").to_ascii_lowercase();
    loop {
        if let Some((_, rule)) = TABLE.iter().find(|(t, _)| *t == tag) {
            return Some(rule);
        }
        let cut = tag.rfind('-')?;
        tag.truncate(cut);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every rule is a header `puy-po` reads, and it puts whole numbers in the forms of the
    // categories, as worked out by hand from the CLDR rules.
    #[test]
    fn rules_choose_the_cldr_forms() {
        let forms = |tag: &str, ns: &[i64]| -> Vec<usize> {
            let header = format!(
                "msgid \"\"\nmsgstr \"Plural-Forms: {}\\n\"\n",
                rule(tag).unwrap()
            );
            let catalog = puy_po::Catalog::parse(&header).unwrap();
            ns.iter().map(|&n| catalog.plural_index(n)).collect()
        };
        let ns = [0, 1, 2, 3, 5, 11, 12, 21, 22, 25, 101, 111];
        for (tag, expected) in [
            ("ja", vec![0; 12]),
            ("en", vec![1, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1]),
            ("fr", vec![0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1]),
            ("pt-BR", vec![0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1]),
            ("pt_PT", vec![1, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1]),
            ("ru", vec![2, 0, 1, 1, 2, 2, 2, 0, 1, 2, 0, 2]),
            ("pl", vec![2, 0, 1, 1, 2, 2, 2, 2, 1, 2, 2, 2]),
            ("cs", vec![2, 0, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2]),
            ("lt", vec![2, 0, 1, 1, 1, 2, 2, 0, 1, 1, 0, 2]),
            ("lv", vec![0, 1, 2, 2, 2, 0, 0, 1, 2, 2, 1, 0]),
            ("ro", vec![1, 0, 1, 1, 1, 1, 1, 2, 2, 2, 2, 1]),
            ("sl", vec![3, 0, 1, 2, 3, 3, 3, 3, 3, 3, 0, 3]),
            ("ar", vec![0, 1, 2, 3, 3, 4, 4, 4, 4, 4, 5, 4]),
            ("ga", vec![4, 0, 1, 2, 2, 4, 4, 4, 4, 4, 4, 4]),
            ("cy", vec![0, 1, 2, 3, 5, 5, 5, 5, 5, 5, 5, 5]),
            ("he", vec![2, 0, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2]),
            ("is", vec![1, 0, 1, 1, 1, 1, 1, 0, 1, 1, 0, 1]),
        ] {
            assert_eq!(forms(tag, &ns), expected, "{tag}");
        }
    }

    // Every rule in the table is read by `puy-po` with the number of forms it declares.
    #[test]
    fn every_rule_parses() {
        for (tag, rule) in TABLE {
            let header = format!("msgid \"\"\nmsgstr \"Plural-Forms: {rule}\\n\"\n");
            let catalog = puy_po::Catalog::parse(&header).unwrap_or_else(|e| panic!("{tag}: {e}"));
            assert!(!catalog.header().uses_default_plural_forms(), "{tag}");
            for n in 0..1000 {
                assert!(
                    catalog.plural_index(n) < catalog.header().nplurals(),
                    "{tag} {n}"
                );
            }
        }
    }

    // A region falls back to its language, and a language not in the table has no rule.
    #[test]
    fn rule_falls_back_to_the_language() {
        assert_eq!(rule("zh-Hant-TW"), Some(ONE_FORM));
        assert_eq!(rule("EN_us"), Some(ENGLISH));
        assert_eq!(rule("xx"), None);
    }
}
