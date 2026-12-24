//! The unit `TestExt.Nullable`: `Option` of value types.
//! Compiled into the test runtime (`puy-testsuite`), and into the shared library of
//! `puy-test-extension`, which the same cases run with (`tests/shared_ext.rs`).

#[puy_ext::pascal_module(unit = "TestExt.Nullable")]
pub mod test_ext_nullable {
    use puy_ext::prelude::*;

    #[pascal_enum(name = "TLevel")]
    pub enum Level {
        Quiet,
        Loud,
    }

    #[pascal_record(name = "TPair")]
    pub struct Pair {
        pub a: i32,
        pub b: String,
    }

    /// A record with fields of `Nullable<T>`.
    #[pascal_record(name = "TOptions")]
    pub struct Options {
        pub port: Option<i32>,
        pub host: Option<String>,
        pub ratio: Option<f64>,
        pub level: Option<Level>,
        pub pair: Option<Pair>,
        pub tags: Option<Vec<String>>,
        pub counts: Vec<Option<i64>>,
    }

    /// `X + 1`, or no value for no value.
    #[pascal_function]
    pub fn next_int(x: Option<i32>) -> Option<i32> {
        x.map(|v| v + 1)
    }

    /// Describes each kind of `Nullable<T>` argument.
    #[pascal_function]
    #[allow(clippy::too_many_arguments)]
    pub fn describe(
        n: Option<i64>,
        f: Option<f64>,
        s: Option<String>,
        u: Option<Utf8String>,
        b: Option<Vec<u8>>,
        c: Option<char>,
        ok: Option<bool>,
        level: Option<Level>,
        pair: Option<Pair>,
    ) -> String {
        fn show<T: std::fmt::Debug>(v: &Option<T>) -> String {
            v.as_ref()
                .map_or_else(|| "-".to_string(), |v| format!("{v:?}"))
        }
        format!(
            "{} {} {} {} {} {} {} {} {}",
            show(&n),
            show(&f),
            show(&s),
            show(&u.map(|u| u.0)),
            show(&b),
            show(&c),
            show(&ok),
            show(&level.map(|l| match l {
                Level::Quiet => "Quiet",
                Level::Loud => "Loud",
            })),
            show(&pair.map(|p| (p.a, p.b))),
        )
    }

    /// `S` repeated `N` times, or no value when either has none.
    #[pascal_function]
    pub fn repeat_text(s: Option<String>, n: Option<i32>) -> Option<String> {
        Some(s?.repeat(usize::try_from(n?).ok()?))
    }

    /// The pair of `A` and `B`, or no value.
    #[pascal_function]
    pub fn make_pair(a: i32, b: &str) -> Option<Pair> {
        (a >= 0).then(|| Pair {
            a,
            b: b.to_string(),
        })
    }

    /// The bytes of `S`, or no value for an empty string.
    #[pascal_function]
    pub fn bytes_of(s: &str) -> Option<Vec<u8>> {
        (!s.is_empty()).then(|| s.as_bytes().to_vec())
    }

    /// `Nullable<Nullable<Boolean>>`: the outer and the inner value.
    #[pascal_function]
    pub fn nested(outer: bool, inner: Option<bool>) -> Option<Option<bool>> {
        outer.then_some(inner)
    }

    /// A `Nullable<T>` that the extension fails to make.
    #[pascal_function]
    pub fn checked_half(x: Option<i32>) -> Result<Option<i32>, PasError> {
        match x {
            Some(v) if v % 2 != 0 => Err(PasError::argument(format!("{v} is odd"))),
            x => Ok(x.map(|v| v / 2)),
        }
    }

    /// Options with the values not given filled in.
    #[pascal_function]
    pub fn fill(o: Options) -> Options {
        Options {
            port: o.port.or(Some(80)),
            host: o.host.or_else(|| Some("localhost".to_string())),
            ratio: o.ratio,
            level: o.level.or(Some(Level::Quiet)),
            pair: o.pair,
            tags: o.tags.map(|mut t| {
                t.push("filled".to_string());
                t
            }),
            counts: o.counts.into_iter().map(|c| c.map(|c| c * 10)).collect(),
        }
    }

    /// Options with no values.
    #[pascal_function]
    pub fn empty_options() -> Options {
        Options {
            port: None,
            host: None,
            ratio: None,
            level: None,
            pair: None,
            tags: None,
            counts: vec![None, Some(-1)],
        }
    }

    /// A class whose limit may have no value.
    #[pascal_class(name = "TLimit")]
    pub struct Limit {
        max: Option<i32>,
    }

    #[pascal_methods]
    impl Limit {
        #[pascal_constructor]
        pub fn create(max: Option<i32>) -> Self {
            Limit { max }
        }

        #[pascal_function(getter = "Max")]
        pub fn get_max(&self) -> Option<i32> {
            self.max
        }

        #[pascal_function(setter = "Max")]
        pub fn set_max(&mut self, max: Option<i32>) {
            self.max = max;
        }

        /// `X` clamped to the limit (unchanged without one).
        pub fn clamp(&self, x: i32) -> i32 {
            self.max.map_or(x, |m| x.min(m))
        }
    }
}
