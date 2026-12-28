# puy-yaml

The YAML 1.2 parser of the Puy standard library (`Puy.Yaml`). It has no dependencies and does no I/O.

```rust
use puy_yaml::{Value, Version};

let doc = puy_yaml::parse("name: web\nports: [80, 443]\n", Version::V1_2)?;
let Value::Mapping(pairs) = &doc.value else { unreachable!() };
let (key, ports) = &pairs[1];
assert_eq!(&**key, "ports");
assert!(matches!(&ports.value, Value::Sequence(items) if items.len() == 2 && ports.is_flow()));
# Ok::<(), puy_yaml::Error>(())
```

- The input is a whole UTF-8 string. A leading byte order mark is skipped. `parse_all` returns every document; `parse` returns one (a null when there is none, an error when there is a second).
- It reads the block and the flow styles, scalars of many lines, anchors and aliases, merge keys (`<<`) and the standard tags (`!!str` and six more). Other tags, and sequences or mappings as keys, are errors.
- Values follow the core schema of YAML 1.2. With `Version::V1_1`, `yes`, `no`, `on` and `off` are booleans too. Keys are not interpreted: they are strings, as written.
- An alias is the same `Rc` as the node of its anchor. Every value carries its byte offset in the input.
- Sequences and mappings nest at most 512 levels. An input has at most 1,000,000 nodes, with aliases counted as copies.
- Errors use one-based line and column numbers. Columns count Unicode scalar values from the start of the line.
