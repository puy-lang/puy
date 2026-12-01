# puy-po

Read, write, and look up gettext PO catalogs for the Puy runtime and translation tools.
Callers provide UTF-8 text and fall back to the original message when a translation is missing.

```rust
use puy_po::Catalog;

let text = r#"msgid ""
msgstr "Language: fr\nPlural-Forms: nplurals=2; plural=(n > 1);\n"

msgctxt "Menu.Open"
msgid "Open"
msgstr "Ouvrir""#;

let catalog = Catalog::parse(text)?;
assert_eq!(catalog.header().language(), Some("fr"));
assert_eq!(catalog.lookup(Some("Menu.Open"), "Open"), Some("Ouvrir"));
let po = catalog.to_po();
assert_eq!(Catalog::parse(&po)?, catalog);
# Ok::<(), puy_po::PoError>(())
```

- A leading byte order mark is allowed. A declared charset must be UTF-8.
- `entries()` returns messages and their metadata in source order. Writing preserves this order and the order of each message's comments. Obsolete `#~` entries are skipped.
  - Near the input byte limit, writing can omit optional whitespace and put literal tabs and carriage returns inside quoted strings.
- `lookup` and `lookup_plural` return `None` for fuzzy, empty, or missing translations. A message is keyed by its context and original text. Plural lookups also check the original plural text.
- Errors use one-based line and column numbers. Columns count Unicode scalar values.
- Input is limited to 16 MiB, one million entries, and 1 MiB per decoded string. Plural expressions are limited to 256 characters and 32 nesting levels, with 1 to 16 translation forms. The default rule is `nplurals=2; plural=(n != 1);`.
