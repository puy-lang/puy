# puy-toml

A TOML 1.0 parser shared by the Puy standard library (`Puy.Toml`) and the `puy` command. It has no dependencies and does no I/O.

```rust
use puy_toml::Value;

let doc = puy_toml::parse("title = \"example\"\n\n[owner]\nname = \"Tom\"\n")?;
let owner = match &doc.get("owner").unwrap().value {
    Value::Table(t) => t,
    _ => unreachable!(),
};
assert_eq!(owner.get("name").unwrap().value, Value::String("Tom".into()));
# Ok::<(), puy_toml::Error>(())
```

- The input is a whole UTF-8 string. A leading byte order mark is skipped. The result is the top-level table, with its keys in input order; every value carries its byte offset in the input.
- `is_inline` tells a table written in braces (or made by a dotted key inside braces); `is_array_of_tables` tells an array made by `[[…]]` headers.
- A date-time is kept as its date, time and offset (in minutes). Fractional seconds are read to the nanosecond; further digits are dropped. A leap second (`60`) is rejected.
- Tables and arrays nest at most 512 levels, the top-level table included.
- Errors use one-based line and column numbers. Columns count Unicode scalar values from the start of the line.
