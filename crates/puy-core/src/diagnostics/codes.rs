//! Registry of error codes (`docs/spec/diagnostics.md` chapters 4–5).
//!
//! Holds the same list as the tables in the spec and checks it against them in tests. Message templates, labels and
//! notes are held by the code that creates the diagnostics in each stage (`lexer`, `parser`, `sema`, etc.); the labels
//! and notes in the expectations under `tests/` are checked against the spec by `puy-testsuite`
//! (`tests/diagnostic_vocabulary.rs`).

use super::Code;

/// One registry entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodeInfo {
    pub code: Code,
    /// The milestone where it is first issued. `None` means reserved.
    pub milestone: Option<u8>,
    /// Name of the warning (only for `W`).
    pub name: Option<&'static str>,
}

const fn e(n: u16, m: u8) -> CodeInfo {
    CodeInfo {
        code: Code::E(n),
        milestone: Some(m),
        name: None,
    }
}

const fn reserved(n: u16) -> CodeInfo {
    CodeInfo {
        code: Code::E(n),
        milestone: None,
        name: None,
    }
}

const fn w(n: u16, m: u8, name: &'static str) -> CodeInfo {
    CodeInfo {
        code: Code::W(n),
        milestone: Some(m),
        name: Some(name),
    }
}

const fn f(n: u16, m: u8) -> CodeInfo {
    CodeInfo {
        code: Code::F(n),
        milestone: Some(m),
        name: None,
    }
}

/// The registry.
pub const CODES: &[CodeInfo] = &[
    // 4.1 Lexical
    e(1, 1),
    e(2, 1),
    e(3, 1),
    e(4, 1),
    e(5, 1),
    e(6, 1),
    e(7, 1),
    e(8, 1),
    e(9, 1),
    // 4.2 Directives
    e(200, 1),
    e(201, 1),
    e(202, 1),
    e(203, 1),
    e(204, 1),
    e(205, 1),
    e(206, 1),
    e(207, 1),
    e(208, 1),
    e(209, 1),
    e(210, 1),
    e(211, 1),
    e(212, 1),
    e(213, 1),
    e(214, 1),
    e(215, 1),
    e(216, 1),
    // 4.3 Syntax
    e(400, 1),
    e(401, 1),
    e(402, 1),
    e(403, 1),
    e(404, 1),
    e(405, 1),
    e(406, 1),
    e(407, 1),
    e(408, 2),
    e(409, 1),
    e(410, 1),
    e(411, 1),
    reserved(412),
    e(413, 1),
    e(414, 1),
    e(415, 2),
    e(416, 2),
    e(417, 2),
    // 4.4 Semantic analysis
    e(700, 1),
    e(701, 1),
    e(702, 1),
    e(703, 1),
    e(704, 1),
    e(705, 1),
    e(706, 1),
    e(707, 1),
    e(708, 1),
    e(709, 2),
    e(710, 1),
    e(711, 1),
    e(712, 1),
    e(713, 1),
    e(714, 1),
    e(715, 1),
    e(716, 1),
    e(717, 1),
    e(718, 1),
    e(719, 1),
    e(720, 1),
    e(721, 1),
    e(722, 1),
    e(723, 1),
    e(724, 1),
    e(725, 1),
    e(726, 1),
    e(727, 2),
    e(728, 2),
    e(729, 2),
    e(730, 2),
    e(731, 2),
    e(732, 2),
    e(733, 2),
    e(734, 2),
    e(735, 2),
    e(736, 2),
    e(737, 2),
    e(738, 2),
    e(739, 2),
    e(740, 2),
    e(741, 3),
    e(742, 3),
    e(743, 3),
    e(744, 3),
    e(745, 3),
    e(746, 3),
    e(747, 3),
    e(748, 3),
    e(749, 3),
    e(750, 3),
    e(751, 3),
    e(752, 3),
    e(753, 3),
    e(754, 3),
    e(755, 3),
    e(756, 3),
    e(757, 4),
    e(758, 4),
    e(759, 4),
    e(760, 4),
    e(761, 4),
    e(762, 4),
    e(763, 4),
    e(764, 4),
    e(765, 4),
    reserved(766),
    e(767, 4),
    e(768, 4),
    e(769, 4),
    e(770, 5),
    e(771, 5),
    e(772, 5),
    e(773, 5),
    e(774, 5),
    e(775, 5),
    e(776, 5),
    e(777, 5),
    e(778, 5),
    e(779, 5),
    e(780, 5),
    e(781, 5),
    e(782, 5),
    e(785, 5),
    e(786, 5),
    e(787, 5),
    e(788, 5),
    e(790, 5),
    e(791, 5),
    e(792, 5),
    e(793, 5),
    e(794, 5),
    e(795, 5),
    e(796, 5),
    e(797, 5),
    e(798, 5),
    e(799, 5),
    // 4.5 Control flow
    e(2000, 1),
    e(2001, 1),
    e(2002, 1),
    reserved(2003),
    e(2004, 1),
    // 4.6 Units and packages
    e(2500, 1),
    e(2501, 1),
    e(2502, 2),
    e(2503, 2),
    e(2504, 2),
    e(2505, 2),
    e(2506, 2),
    e(2507, 1),
    e(2508, 5),
    e(2509, 5),
    e(2510, 5),
    e(2511, 5),
    e(2512, 5),
    e(2513, 5),
    e(2514, 5),
    e(2515, 5),
    e(2516, 5),
    e(2517, 7),
    // 4.7 Removed features
    e(3000, 1),
    e(3001, 1),
    e(3002, 1),
    e(3003, 1),
    e(3004, 1),
    e(3005, 1),
    e(3006, 1),
    e(3007, 1),
    e(3008, 1),
    e(3009, 3),
    e(3010, 1),
    e(3011, 1),
    e(3012, 1),
    e(3013, 1),
    e(3014, 3),
    e(3015, 1),
    e(3016, 1),
    e(3017, 3),
    e(3018, 3),
    e(3019, 3),
    e(3020, 3),
    e(3021, 3),
    e(3022, 5),
    e(3023, 5),
    // 4.8 Unsupported features and code generation limits
    e(3200, 1),
    e(3400, 1),
    // Attributes (`docs/spec/attributes.md` 8)
    e(3401, 3),
    e(3402, 3),
    // Chapter 5 Warnings
    w(1, 1, "unused-variable"),
    w(2, 2, "unused-value"),
    w(3, 1, "unreachable-code"),
    w(4, 1, "ignored-directive"),
    w(5, 1, "directive-placement"),
    w(6, 1, "uses-in-clause"),
    w(7, 1, "platform-symbol"),
    w(8, 1, "user-message"),
    w(9, 1, "ignored-calling-convention"),
    w(10, 1, "ignored-hint-directive"),
    w(11, 3, "deprecated"),
    w(12, 3, "experimental"),
    w(13, 5, "source-extension"),
    w(14, 1, "unknown-warning-name"),
    w(15, 1, "misplaced-metadata"),
    w(16, 2, "ignored-packed"),
    w(17, 2, "unused-parameter"),
    w(18, 1, "empty-statement"),
    w(19, 2, "unreachable-handler"),
    w(20, 2, "legacy-unit-init"),
    w(21, 3, "hidden-virtual-method"),
    w(22, 3, "ignored-property-specifier"),
    w(23, 3, "temporary-method-reference"),
    w(24, 3, "self-capture-cycle"),
    w(25, 3, "unknown-attribute"),
    w(26, 3, "unneeded-reintroduce"),
    w(27, 5, "duplicate-test-case"),
    w(28, 5, "non-transferable-exception"),
    // Given by the VM while the program runs (`docs/spec/tasks.md` chapter 10)
    w(29, 5, "long-host-operation"),
    w(30, 5, "unretrieved-task-exception"),
    w(31, 5, "isolate-still-running"),
    w(32, 5, "unretrieved-isolate-exception"),
    w(33, 5, "tls-verification-disabled"),
    // Given by the compiler (after the runtime warnings above)
    w(34, 5, "log-field-key"),
    // Given by the VM while the program runs (`docs/spec/tasks.md` 10.3)
    w(35, 5, "log-handler-failed"),
    // Given by the toolchain: packages, `puy build` and `puy fmt` (M5f)
    w(36, 5, "symlink-in-source"),
    w(37, 5, "unmatched-resource-override"),
    w(38, 5, "deprecated-license"),
    w(39, 5, "unmatched-resource-glob"),
    w(40, 5, "executable-key-ignored"),
    w(41, 5, "icon-size"),
    w(42, 5, "invalid-fmt-marker"),
    // Given by the VM while the program runs (`docs/spec/packages.md` 10.4)
    w(43, 5, "invalid-package-translation"),
    // Given by `puy build` (`docs/spec/build.md` 2.5)
    w(44, 5, "debug-runtime"),
    // Given by `puy check` on the translations of `[translations]` (`docs/spec/packages.md` 10.4)
    w(45, 5, "invalid-translation"),
    // The documentation comments (`docs/spec/doc-comments.md` 7)
    w(46, 7, "unknown-doc-parameter"),
    w(47, 7, "unknown-doc-exception"),
    w(48, 7, "xml-doc-comment"),
    w(49, 7, "unused-doc-comment"),
    // The colors of `Puy.Imaging` (`docs/spec/stdlib/Puy.Imaging/README.md` 2.1)
    w(50, 7, "six-digit-color"),
    // 4.9 Fatal errors
    f(1, 1),
    f(2, 1),
    f(3, 1),
    f(4, 1),
    f(5, 1),
    f(6, 1),
    f(7, 5),
    f(8, 5),
    f(9, 7),
];

/// Warnings disabled by default (chapter 5).
pub const WARNINGS_OFF_BY_DEFAULT: &[Code] = &[Code::W(17)];

/// The runtime warnings (chapter 5): given by the VM while the program runs and switched by the
/// runtime setting `runtime-warnings` (`docs/spec/tasks.md` 10.0), not by `{$WARN}` and
/// `[warnings]`. In the order of their codes.
pub const RUNTIME_WARNINGS: &[Code] = &[
    Code::W(29),
    Code::W(30),
    Code::W(31),
    Code::W(32),
    Code::W(33),
    Code::W(35),
    Code::W(43),
];

/// Whether `code` is a runtime warning.
pub fn is_runtime_warning(code: Code) -> bool {
    RUNTIME_WARNINGS.contains(&code)
}

pub fn lookup(code: Code) -> Option<&'static CodeInfo> {
    CODES.iter().find(|c| c.code == code)
}

pub fn warning_name(code: Code) -> Option<&'static str> {
    lookup(code).and_then(|c| c.name)
}

/// Looks up a code by warning name (case-insensitive).
pub fn warning_by_name(name: &str) -> Option<Code> {
    CODES
        .iter()
        .find(|c| c.name.is_some_and(|n| n.eq_ignore_ascii_case(name)))
        .map(|c| c.code)
}

/// Mapping from Delphi warning names (chapter 5).
pub fn delphi_warning_name(name: &str) -> Option<&'static str> {
    let upper = name.to_ascii_uppercase();
    Some(match upper.as_str() {
        "SYMBOL_DEPRECATED" | "UNIT_DEPRECATED" => "deprecated",
        "SYMBOL_EXPERIMENTAL" | "UNIT_EXPERIMENTAL" => "experimental",
        "SYMBOL_PLATFORM" | "UNIT_PLATFORM" | "SYMBOL_LIBRARY" | "UNIT_LIBRARY" => {
            "ignored-hint-directive"
        }
        "HIDDEN_VIRTUAL" => "hidden-virtual-method",
        _ => return None,
    })
}

/// All registered warning names (used for similar-name suggestions).
pub fn warning_names() -> impl Iterator<Item = &'static str> {
    CODES.iter().filter_map(|c| c.name)
}

/// Similar names (2.1): measures the case-insensitive edit distance and picks the smallest among those within 1/3 of the
/// name's length (at most 2). `None` if two or more candidates tie at the same distance.
pub fn similar_name<'a>(name: &str, candidates: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let lower = name.to_ascii_lowercase();
    let limit = (lower.chars().count() / 3).min(2);
    let mut best: Option<(usize, &'a str)> = None;
    let mut tie = false;
    for c in candidates {
        let d = levenshtein(&lower, &c.to_ascii_lowercase());
        if d > limit {
            continue;
        }
        match best {
            Some((bd, _)) if d > bd => {}
            Some((bd, _)) if d == bd => tie = true,
            _ => {
                best = Some((d, c));
                tie = false;
            }
        }
    }
    match best {
        Some((_, c)) if !tie => Some(c),
        _ => None,
    }
}

fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        for j in 1..=b.len() {
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_duplicates_and_sorted() {
        for pair in CODES.windows(2) {
            assert!(pair[0].code < pair[1].code, "{:?} {:?}", pair[0], pair[1]);
        }
    }

    #[test]
    fn warning_names_unique() {
        let names: Vec<_> = warning_names().collect();
        let mut sorted = names.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(names.len(), sorted.len());
        assert_eq!(warning_by_name("Unused-Variable"), Some(Code::W(1)));
        assert_eq!(warning_by_name("unused_variable"), None);
    }

    #[test]
    fn similar() {
        assert_eq!(
            similar_name("unused_variable", warning_names()),
            Some("unused-variable")
        );
        assert_eq!(similar_name("xyz", warning_names()), None);
        assert_eq!(
            similar_name("RANGECHECK", ["RANGECHECKS", "OVERFLOWCHECKS"].into_iter()),
            Some("RANGECHECKS")
        );
    }

    #[test]
    fn registry_matches_spec_tables() {
        // Check against the tables in the spec (docs/spec/diagnostics.md) in both directions.
        // The spec is read at run time because the public repository does not ship `docs/`;
        // there the check is skipped.
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/spec/diagnostics.md");
        let Ok(spec) = std::fs::read_to_string(&path) else {
            return;
        };
        let mut in_table = Vec::new();
        for line in spec.lines() {
            if let Some(rest) = line.strip_prefix("| ")
                && let Some(head) = rest.get(..5)
                && let Some(code) = Code::parse(head)
                && rest.as_bytes().get(5) == Some(&b' ')
            {
                in_table.push(code);
            }
        }
        in_table.sort();
        in_table.dedup();
        let registry: Vec<Code> = CODES.iter().map(|c| c.code).collect();
        assert_eq!(registry, in_table);
    }
}
