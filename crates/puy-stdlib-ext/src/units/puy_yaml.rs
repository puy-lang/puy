//! The YAML parser of `puy-yaml` for the Pascal unit `Puy.Yaml`: the tree goes to Pascal as a
//! flat list of nodes, which `Puy.Yaml` builds into its DOM (docs/design/serialization.md 8.5).

#[puy_ext::pascal_module(unit = "Puy.Yaml.Native")]
pub mod native {
    use std::collections::HashMap;
    use std::rc::Rc;

    use puy_yaml::{Error, Node, Value, Version};

    /// One value of the tree, in pre-order: a sequence or a mapping is followed by its `count`
    /// children (a mapping's children carry their keys).
    #[pascal_record(name = "TYamlNode")]
    pub struct FlatNode {
        /// 0 null, 1 string, 2 integer, 3 float, 4 boolean, 5 sequence, 6 mapping
        pub kind: u8,
        /// A sequence or a mapping written in brackets
        pub flow: bool,
        /// The key in a mapping, an index into the texts
        pub key: i32,
        /// The index of a string in the texts, or the number of the children
        pub count: i32,
        /// The integer, or 1 / 0 for a boolean
        pub int: i64,
        pub float: f64,
    }

    #[pascal_record(name = "TYamlParsed")]
    pub struct Parsed {
        pub ok: bool,
        pub message: String,
        pub line: i32,
        /// In UTF-16 code units from the start of the line, from 1
        pub column: i32,
        /// A sequence of the documents
        pub nodes: Vec<FlatNode>,
        /// The strings and the keys: the copies of an alias share theirs, so that a long string
        /// with many aliases stays one
        pub texts: Vec<String>,
    }

    fn count(n: usize) -> i32 {
        i32::try_from(n).unwrap_or(i32::MAX)
    }

    #[derive(Default)]
    struct Flat {
        nodes: Vec<FlatNode>,
        texts: Vec<String>,
        /// The index of each text by its address (the tree keeps the texts alive meanwhile)
        known: HashMap<*const u8, i32>,
    }

    impl Flat {
        /// The index of `text`; `shared` when it may come again.
        fn text(&mut self, text: &Rc<str>, shared: bool) -> i32 {
            if !shared {
                self.texts.push(text.to_string());
                return count(self.texts.len() - 1);
            }
            *self.known.entry(text.as_ptr()).or_insert_with(|| {
                self.texts.push(text.to_string());
                count(self.texts.len() - 1)
            })
        }

        fn push(&mut self, kind: u8, key: i32) -> &mut FlatNode {
            self.nodes.push(FlatNode {
                kind,
                flow: false,
                key,
                count: 0,
                int: 0,
                float: 0.0,
            });
            self.nodes.last_mut().expect("a node was just added")
        }

        /// Appends `node` and its children (recursion bounded by `puy_yaml::MAX_DEPTH`, their
        /// number by `puy_yaml::MAX_NODES`).
        fn add(&mut self, key: i32, node: &Rc<Node>, shared: bool) {
            // The node of an alias, or in one
            let shared = shared || Rc::strong_count(node) > 1;
            match &node.value {
                Value::Null => {
                    self.push(0, key);
                }
                Value::String(s) => {
                    let text = self.text(s, shared);
                    self.push(1, key).count = text;
                }
                Value::Integer(i) => self.push(2, key).int = *i,
                Value::Float(f) => self.push(3, key).float = *f,
                Value::Boolean(b) => self.push(4, key).int = i64::from(*b),
                Value::Sequence(items) => {
                    let flat = self.push(5, key);
                    flat.flow = node.is_flow();
                    flat.count = count(items.len());
                    for item in items {
                        self.add(0, item, shared);
                    }
                }
                Value::Mapping(pairs) => {
                    let flat = self.push(6, key);
                    flat.flow = node.is_flow();
                    flat.count = count(pairs.len());
                    for (key, value) in pairs {
                        // A merged key has more owners too
                        let key = self.text(key, shared || Rc::strong_count(key) > 1);
                        self.add(key, value, shared);
                    }
                }
            }
        }
    }

    fn failed(source: &str, error: Error) -> Parsed {
        let column = source[error.line_start..error.offset]
            .encode_utf16()
            .count();
        Parsed {
            ok: false,
            message: error.message,
            line: count(error.line),
            column: count(column + 1),
            nodes: Vec::new(),
            texts: Vec::new(),
        }
    }

    /// Parses `source`: the first node is a sequence of its documents. With `old_words`,
    /// `yes`, `no`, `on` and `off` are booleans. With `single`, it is one
    /// document (a null for an input with none), and a second one is an error.
    #[pascal_function]
    pub fn parse(source: &str, old_words: bool, single: bool) -> Parsed {
        let version = if old_words {
            Version::V1_1
        } else {
            Version::V1_2
        };
        let documents = if single {
            puy_yaml::parse(source, version).map(|document| vec![document])
        } else {
            puy_yaml::parse_all(source, version)
        };
        let documents = match documents {
            Ok(documents) => documents,
            Err(e) => return failed(source, e),
        };
        let mut flat = Flat::default();
        flat.push(5, 0).count = count(documents.len());
        for document in &documents {
            flat.add(0, document, false);
        }
        Parsed {
            ok: true,
            message: String::new(),
            line: 0,
            column: 0,
            nodes: flat.nodes,
            texts: flat.texts,
        }
    }
}
