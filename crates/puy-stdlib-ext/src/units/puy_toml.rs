//! The TOML parser of `puy-toml` for the Pascal unit `Puy.Toml`: the tree goes to Pascal as a
//! flat list of nodes, which `Puy.Toml` builds into its DOM (docs/design/serialization.md 8.1).

#[puy_ext::pascal_module(unit = "Puy.Toml.Native")]
pub mod native {
    use puy_toml::{DatetimeKind, Item, Table, Value};

    /// One value of the tree, in pre-order: a table or an array is followed by its `count`
    /// children (a table's children carry their keys).
    #[pascal_record(name = "TTomlNode")]
    pub struct Node {
        /// 0 string, 1 integer, 2 float, 3 boolean, 4 date-time, 5 array, 6 table
        pub kind: u8,
        /// A table written in braces, or an array made by `[[…]]` headers
        pub marked: bool,
        pub key: String,
        pub count: i32,
        pub text: String,
        /// The integer, or 1 / 0 for a boolean
        pub int: i64,
        pub float: f64,
        /// 0 offset date-time, 1 local date-time, 2 local date, 3 local time
        pub date_kind: u8,
        pub year: i32,
        pub month: i32,
        pub day: i32,
        pub hour: i32,
        pub minute: i32,
        pub second: i32,
        pub nanosecond: i32,
        /// The offset from UTC in minutes
        pub offset: i32,
    }

    #[pascal_record(name = "TTomlParsed")]
    pub struct Parsed {
        pub ok: bool,
        pub message: String,
        pub line: i32,
        /// In UTF-16 code units from the start of the line, from 1
        pub column: i32,
        pub nodes: Vec<Node>,
    }

    fn empty(key: &str) -> Node {
        Node {
            kind: 0,
            marked: false,
            key: key.to_string(),
            count: 0,
            text: String::new(),
            int: 0,
            float: 0.0,
            date_kind: 0,
            year: 0,
            month: 0,
            day: 0,
            hour: 0,
            minute: 0,
            second: 0,
            nanosecond: 0,
            offset: 0,
        }
    }

    fn count(n: usize) -> i32 {
        i32::try_from(n).unwrap_or(i32::MAX)
    }

    /// Appends `item` and its children (recursion bounded by `puy_toml::MAX_DEPTH`).
    fn flatten(key: &str, item: &Item, nodes: &mut Vec<Node>) {
        let mut node = empty(key);
        match &item.value {
            Value::String(s) => node.text = s.clone(),
            Value::Integer(i) => {
                node.kind = 1;
                node.int = *i;
            }
            Value::Float(f) => {
                node.kind = 2;
                node.float = *f;
            }
            Value::Boolean(b) => {
                node.kind = 3;
                node.int = i64::from(*b);
            }
            Value::Datetime(d) => {
                node.kind = 4;
                node.date_kind = match d.kind() {
                    DatetimeKind::OffsetDatetime => 0,
                    DatetimeKind::LocalDatetime => 1,
                    DatetimeKind::LocalDate => 2,
                    DatetimeKind::LocalTime => 3,
                };
                if let Some(date) = d.date {
                    node.year = i32::from(date.year);
                    node.month = i32::from(date.month);
                    node.day = i32::from(date.day);
                }
                if let Some(time) = d.time {
                    node.hour = i32::from(time.hour);
                    node.minute = i32::from(time.minute);
                    node.second = i32::from(time.second);
                    node.nanosecond = count(time.nanosecond as usize);
                }
                node.offset = i32::from(d.offset.unwrap_or(0));
            }
            Value::Array(a) => {
                node.kind = 5;
                node.marked = a.is_array_of_tables();
                node.count = count(a.items().len());
                nodes.push(node);
                for child in a.items() {
                    flatten("", child, nodes);
                }
                return;
            }
            Value::Table(t) => {
                nodes.push(table_node(key, t));
                flatten_entries(t, nodes);
                return;
            }
        }
        nodes.push(node);
    }

    fn table_node(key: &str, t: &Table) -> Node {
        let mut node = empty(key);
        node.kind = 6;
        node.marked = t.is_inline();
        node.count = count(t.len());
        node
    }

    fn flatten_entries(t: &Table, nodes: &mut Vec<Node>) {
        for (key, child) in t.iter() {
            flatten(key, child, nodes);
        }
    }

    /// Parses `source` as a TOML 1.0 document: the nodes of the top-level table (the first one),
    /// or the error with its line and column.
    #[pascal_function]
    pub fn parse(source: &str) -> Parsed {
        match puy_toml::parse(source) {
            Ok(table) => {
                let mut nodes = vec![table_node("", &table)];
                flatten_entries(&table, &mut nodes);
                Parsed { ok: true, message: String::new(), line: 0, column: 0, nodes }
            }
            Err(e) => {
                let before = &source[..e.offset];
                let line_start = before.rfind('\n').map_or(0, |i| i + 1);
                let column = before[line_start..].encode_utf16().count() + 1;
                Parsed {
                    ok: false,
                    message: e.message,
                    line: i32::try_from(e.line).unwrap_or(i32::MAX),
                    column: count(column),
                    nodes: Vec::new(),
                }
            }
        }
    }
}
