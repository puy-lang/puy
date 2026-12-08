//! The extensions the test cases use (`docs/design/testing.md` 3.7): `TestExt`, a small
//! extension written with the attributes of `puy-ext` (`docs/spec/extensions.md` chapter 7) that
//! exercises the calls, the values, the exceptions, the classes and the callbacks of the
//! extension mechanism, `TestExtBad`, a registration table written by hand whose
//! declarations break the rules of `native` (for the diagnostics E0771–E0773; the attributes
//! cannot write such declarations), `TestExt.OSHandle`, which uses the OS handles that
//! streams lend and hand over (`docs/design/net.md` 10), and `TestExt.Nullable`, which passes
//! `Option` of value types as `Nullable<T>`.

use puy_core::ext::{Extension, ExtensionSet, fingerprint};

pub use test_ext::{EXTENSION as TEST_EXT, SOURCE};

/// The extensions of the test runtime: the standard library's, as every runtime registers them,
/// and the test extensions.
pub fn extensions() -> ExtensionSet {
    puy_stdlib_ext::extensions()
        .with(&TEST_EXT)
        .with(&TEST_EXT_BAD)
        .with(test_ext_offload::extension())
        .with(test_ext_os_handle::extension())
        .with(test_ext_nullable::extension())
}

#[puy_ext::pascal_module(unit = "TestExt.Offload")]
mod test_ext_offload {
    use std::future::Future;

    use puy_ext::prelude::*;

    /// Simulates blocking Rust work and returns its value to Pascal.
    #[pascal_function(cancel = "detach")]
    pub fn offload_answer(
        ctx: &mut CallCtx<'_>,
        delay_ms: i32,
    ) -> impl Future<Output = Result<i32, PasError>> + 'static {
        ctx.offload(move || {
            if delay_ms > 0 {
                std::thread::sleep(std::time::Duration::from_millis(delay_ms as u64));
            }
            42
        })
    }

    /// Runs two jobs on a lane of its own, the first after `delay_ms`, and tells whether both ran
    /// on one thread that is not the isolate's (`docs/spec/extensions.md` 5.8).
    #[pascal_function(cancel = "detach")]
    pub fn lane_threads(
        ctx: &mut CallCtx<'_>,
        delay_ms: i32,
    ) -> impl Future<Output = Result<String, PasError>> + 'static {
        let lane = ctx.lane();
        let isolate = std::thread::current().id();
        Box::pin(async move {
            let lane = lane?;
            let first = lane
                .run(move || {
                    if delay_ms > 0 {
                        std::thread::sleep(std::time::Duration::from_millis(delay_ms as u64));
                    }
                    std::thread::current().id()
                })
                .await?;
            let second = lane.run(|| std::thread::current().id()).await?;
            Ok(format!(
                "one thread: {}, off the isolate: {}",
                first == second,
                first != isolate
            ))
        })
    }
}

#[puy_ext::pascal_module(unit = "TestExt")]
mod test_ext {
    use std::cell::Cell;
    use std::future::Future;
    use std::pin::Pin;
    use std::task::{Context, Poll};

    use puy_ext::prelude::*;

    /// The largest count the tests use.
    #[pascal_const]
    pub const TEST_LIMIT: i32 = 100;

    #[pascal_const(name = "TestGreeting")]
    pub const GREETING: &str = "it's\tok";

    #[pascal_exception(name = "ETestError")]
    pub struct TestError;

    /// An exception whose parent is a built-in class.
    #[pascal_exception(name = "ETestRange", parent = ERangeError)]
    pub struct TestRange;

    #[pascal_enum(name = "TColor")]
    pub enum Color {
        Red,
        Green,
        #[pascal(name = "Azure")]
        Blue,
    }

    /// A part of a string: where it starts (0-based, in UTF-16 code units) and its length.
    #[pascal_record(name = "TSpan")]
    pub struct Span {
        pub start: i64,
        pub length: i32,
    }

    /// A record whose fields are of every kind a record can hold: kept as a block in its
    /// containers, as it takes more than 16 slots once its `TSpan` is laid out flat in it.
    #[pascal_record(name = "TEntry")]
    pub struct Entry {
        name: String,
        size: f64,
        ratio: f32,
        color: Color,
        initial: PasChar,
        ok: bool,
        tag: Utf8String,
        data: Vec<u8>,
        spans: Vec<Span>,
        first: Span,
        n1: u8,
        n2: i16,
        n3: u16,
        n4: u32,
        n5: u64,
        n6: i8,
        n7: char,
    }

    #[pascal_callback(name = "TIntFunc")]
    pub type IntFunc = fn(x: i32) -> i32;

    #[pascal_callback(name = "TStrFunc")]
    pub type StrFunc = fn(s: &str) -> String;

    #[pascal_callback(name = "TIntProc")]
    pub type IntProc = fn(x: i32);

    thread_local! {
        /// The number of [`Counter`]s alive on this thread (each case runs on a thread of its
        /// own).
        static LIVE: Cell<i32> = const { Cell::new(0) };
    }

    /// A counter whose state is a Rust value.
    #[pascal_class(name = "TCounter")]
    pub struct Counter {
        value: i32,
    }

    #[pascal_methods]
    impl Counter {
        fn new(value: i32) -> Counter {
            LIVE.with(|l| l.set(l.get() + 1));
            Counter { value }
        }

        #[pascal_constructor]
        pub fn create(start: i32) -> Self {
            Counter::new(start)
        }

        pub fn increment(&mut self) {
            self.value += 1;
        }

        #[pascal_function(getter = "Count")]
        pub fn value(&self) -> i32 {
            self.value
        }

        #[pascal_function(setter = "Count")]
        pub fn set_count(&mut self, v: i32) {
            self.value = v;
        }

        /// Calls `F` with each value from 1 to `Value`, holding the counter while it runs.
        pub fn each(&mut self, ctx: &mut CallCtx<'_>, f: PasFn<IntProc>) -> Result<(), PasError> {
            // Held mutably while the callback runs: a callback that touches the counter
            // re-enters it
            for i in 1..=self.value {
                ctx.call(&f, vec![Value::from(i)])?;
            }
            Ok(())
        }

        pub fn same(this: PasObj<Self>) -> PasObj<Self> {
            this
        }

        /// The number of counters whose Rust value is alive.
        pub fn live() -> i32 {
            LIVE.with(Cell::get)
        }
    }

    impl Drop for Counter {
        fn drop(&mut self) {
            LIVE.with(|l| l.set(l.get() - 1));
        }
    }

    /// Holds a callable value in its Rust value, and calls it.
    #[pascal_class(name = "THolder")]
    pub struct Holder {
        f: PasFn<IntFunc>,
    }

    #[pascal_methods]
    impl Holder {
        #[pascal_constructor]
        pub fn create(f: PasFn<IntFunc>) -> Self {
            Holder { f }
        }

        pub fn call(&self, ctx: &mut CallCtx<'_>, x: i32) -> Result<i32, PasError> {
            int_result(ctx.call(&self.f, vec![Value::from(x)])?)
        }
    }

    /// A class without a constructor: its instances come from `NewTicket`.
    #[pascal_class(name = "TTicket")]
    pub struct Ticket(i32);

    #[pascal_methods]
    impl Ticket {
        pub fn id(&self) -> i32 {
            self.0
        }
    }

    /// The `Integer` a callback returned.
    fn int_result(v: Value) -> Result<i32, PasError> {
        let v = v
            .as_int()
            .ok_or_else(|| PasError::invalid_operation("not an ordinal"))?;
        i32::try_from(v).map_err(|_| PasError::range_error("out of range"))
    }

    #[pascal_function]
    pub fn add(a: i32, b: i32) -> Result<i32, PasError> {
        a.checked_add(b)
            .ok_or_else(|| PasError::new("EIntOverflow", "Add overflowed"))
    }

    #[pascal_function]
    pub fn add_int64(a: i64, b: i64) -> i64 {
        a.wrapping_add(b)
    }

    #[pascal_function]
    pub fn half(x: f64) -> f64 {
        x / 2.0
    }

    #[pascal_function]
    pub fn half_single(x: f32) -> f32 {
        x / 2.0
    }

    #[pascal_function]
    pub fn negate(b: bool) -> bool {
        !b
    }

    /// The next `Char` (a lone surrogate is out of range).
    #[pascal_function]
    pub fn next_char(c: PasChar) -> Result<PasChar, PasError> {
        let ch = c
            .to_char()
            .ok_or_else(|| PasError::range_error(format!("#{} is not a character", c.0)))?;
        Ok(char::from_u32(ch as u32 + 1)
            .and_then(PasChar::from_char)
            .unwrap_or(c))
    }

    /// The next Unicode scalar value (`UCS4Char`).
    #[pascal_function]
    pub fn next_scalar(c: char) -> char {
        char::from_u32(c as u32 + 1).unwrap_or(c)
    }

    #[pascal_function]
    pub fn next_color(c: Color) -> Color {
        match c {
            Color::Red => Color::Green,
            Color::Green => Color::Blue,
            Color::Blue => Color::Red,
        }
    }

    #[pascal_function]
    pub fn fail_test_range() -> Result<(), PasError> {
        Err(TestRange::error("too far"))
    }

    #[pascal_function]
    pub fn inc1(x: i32) -> i32 {
        x + 1
    }

    /// Upper-cases ASCII letters without converting the string (`PasStr` in, `PasString` out).
    #[pascal_function]
    pub fn upper(s: PasStr<'_>) -> PasString {
        let units: Vec<u16> = s
            .units()
            .map(|u| {
                if (u16::from(b'a')..=u16::from(b'z')).contains(&u) {
                    u - 32
                } else {
                    u
                }
            })
            .collect();
        PasString::from_utf16(units)
    }

    #[pascal_function]
    pub fn utf8_len(s: &str) -> i32 {
        s.len() as i32
    }

    #[pascal_function]
    pub fn utf16_len(s: PasStr<'_>) -> i32 {
        s.len() as i32
    }

    #[pascal_function]
    pub fn utf8_echo(s: Utf8String) -> Utf8String {
        Utf8String(format!("<{}>", s.0))
    }

    #[pascal_function]
    pub fn checksum(b: &[u8]) -> i32 {
        b.iter().map(|x| i32::from(*x)).sum()
    }

    #[pascal_function]
    pub fn reverse(b: &[u8]) -> Vec<u8> {
        b.iter().rev().copied().collect()
    }

    #[pascal_function]
    pub fn fail(msg: &str) -> Result<(), PasError> {
        Err(TestError::error(msg))
    }

    #[pascal_function(name = "FailIO")]
    pub fn fail_io(code: i32) -> Result<(), PasError> {
        Err(PasError::in_out("disk on fire", i64::from(code)))
    }

    #[pascal_function]
    pub fn fail_range() -> Result<(), PasError> {
        Err(PasError::range_error("out of the test range"))
    }

    #[pascal_function]
    pub fn fail_isolate(msg: &str) -> Result<(), PasError> {
        Err(PasError::new("EIsolateError", msg))
    }

    #[pascal_function]
    pub fn apply(ctx: &mut CallCtx<'_>, f: PasFn<IntFunc>, x: i32) -> Result<i32, PasError> {
        int_result(ctx.call(&f, vec![Value::from(x)])?)
    }

    #[pascal_function]
    pub fn apply_str(
        ctx: &mut CallCtx<'_>,
        f: PasFn<StrFunc>,
        s: &str,
    ) -> Result<String, PasError> {
        let r = ctx.call(&f, vec![Value::from(s)])?;
        Ok(format!("[{}]", r.into_string().unwrap_or_default()))
    }

    /// Calls `F(X)`; an exception of the callback is caught here, and the result is then -1.
    #[pascal_function]
    pub fn try_apply(ctx: &mut CallCtx<'_>, f: PasFn<IntFunc>, x: i32) -> Result<i32, PasError> {
        match ctx.call(&f, vec![Value::from(x)]) {
            Ok(v) => int_result(v),
            Err(PasError::Halt) => Err(PasError::Halt),
            Err(_) => Ok(-1),
        }
    }

    /// Calls `F` with two arguments, one more than its signature takes (`EArgumentException`).
    #[pascal_function]
    pub fn apply_two(ctx: &mut CallCtx<'_>, f: PasFn<IntFunc>) -> Result<i32, PasError> {
        int_result(ctx.call(&f, vec![Value::from(1), Value::from(2)])?)
    }

    /// Sets the environment variable `name` for the isolate through `CallCtx::set_env_var`
    /// (`EArgumentException` for a name it refuses).
    #[pascal_function]
    pub fn set_env(ctx: &mut CallCtx<'_>, name: &str, value: &str) -> Result<(), PasError> {
        ctx.set_env_var(name, Some(value))
    }

    /// Starts a task that calls `F(X)` (`ctx.spawn_call`) and waits for its result.
    #[pascal_function]
    pub fn spawn_apply(
        ctx: &mut CallCtx<'_>,
        f: PasFn<IntFunc>,
        x: i32,
    ) -> impl Future<Output = Result<i32, PasError>> + 'static {
        let call = ctx.spawn_call(&f, vec![Value::from(x)]);
        async move { int_result(call.await?) }
    }

    /// Starts a task that calls `F(S)` and waits for its result, in brackets.
    #[pascal_function]
    pub fn spawn_apply_str(
        ctx: &mut CallCtx<'_>,
        f: PasFn<StrFunc>,
        s: &str,
    ) -> impl Future<Output = Result<String, PasError>> + 'static {
        let call = ctx.spawn_call(&f, vec![Value::from(s)]);
        async move {
            let r = call.await?;
            Ok(format!("[{}]", r.into_string().unwrap_or_default()))
        }
    }

    /// Starts two tasks, `F(A)` and `F(B)`, then waits for the first and the second: the sum of
    /// their results.
    #[pascal_function]
    pub fn spawn_apply_both(
        ctx: &mut CallCtx<'_>,
        f: PasFn<IntFunc>,
        a: i32,
        b: i32,
    ) -> impl Future<Output = Result<i32, PasError>> + 'static {
        let first = ctx.spawn_call(&f, vec![Value::from(a)]);
        let second = ctx.spawn_call(&f, vec![Value::from(b)]);
        async move { Ok(int_result(first.await?)? + int_result(second.await?)?) }
    }

    /// Starts a task that calls `F` with two arguments, one more than its signature takes: the
    /// future gives out `EArgumentException`.
    #[pascal_function]
    pub fn spawn_apply_two(
        ctx: &mut CallCtx<'_>,
        f: PasFn<IntFunc>,
    ) -> impl Future<Output = Result<i32, PasError>> + 'static {
        let call = ctx.spawn_call(&f, vec![Value::from(1), Value::from(2)]);
        async move { int_result(call.await?) }
    }

    /// Starts a task that calls `F(X)` and drops its future at once, which cancels the task.
    #[pascal_function]
    pub fn spawn_and_drop(ctx: &mut CallCtx<'_>, f: PasFn<IntProc>, x: i32) {
        drop(ctx.spawn_call(&f, vec![Value::from(x)]));
    }

    /// Calls `F(1)`, then starts a detached task that calls `F(2)` and drops its future, and
    /// returns how the call ended (`Halt` stays `Halt`).
    #[pascal_function]
    pub fn call_then_spawn(ctx: &mut CallCtx<'_>, f: PasFn<IntFunc>) -> Result<i32, PasError> {
        let r = ctx.call(&f, vec![Value::from(1)]);
        drop(ctx.spawn_detached(&f, vec![Value::from(2)]));
        int_result(r?)
    }

    thread_local! {
        /// The futures [`spawn_kept`] keeps, until [`drop_kept`].
        static KEPT: std::cell::RefCell<Vec<TaskCall>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    /// Starts a task that calls `F(X)` and keeps its future (the task is not canceled by a drop
    /// until [`drop_kept`]).
    #[pascal_function]
    pub fn spawn_kept(ctx: &mut CallCtx<'_>, f: PasFn<IntProc>, x: i32) {
        let call = ctx.spawn_call(&f, vec![Value::from(x)]);
        KEPT.with(|k| k.borrow_mut().push(call));
    }

    /// Drops the futures [`spawn_kept`] kept.
    #[pascal_function]
    pub fn drop_kept() {
        let kept = KEPT.with(|k| std::mem::take(&mut *k.borrow_mut()));
        drop(kept);
    }

    thread_local! {
        /// The callable value [`keep_func`] keeps, until [`drop_func`].
        static KEPT_FUNC: std::cell::RefCell<Option<PasFn<IntFunc>>> =
            const { std::cell::RefCell::new(None) };
    }

    /// Keeps `F` (a counted reference) until [`drop_func`].
    #[pascal_function]
    pub fn keep_func(f: PasFn<IntFunc>) {
        KEPT_FUNC.with(|k| *k.borrow_mut() = Some(f));
    }

    /// Lets go of the callable value [`keep_func`] kept: when it was the last reference, the VM
    /// lets go of the value as the call returns.
    #[pascal_function]
    pub fn drop_func() {
        let kept = KEPT_FUNC.with(|k| k.borrow_mut().take());
        drop(kept);
    }

    /// Starts a detached task that calls `F(X)` and drops its future: the task runs on.
    #[pascal_function]
    pub fn spawn_detached_proc(ctx: &mut CallCtx<'_>, f: PasFn<IntProc>, x: i32) {
        drop(ctx.spawn_detached(&f, vec![Value::from(x)]));
    }

    /// Starts a detached task that calls `F(X)` and waits for its result.
    #[pascal_function]
    pub fn spawn_detached_apply(
        ctx: &mut CallCtx<'_>,
        f: PasFn<IntFunc>,
        x: i32,
    ) -> impl Future<Output = Result<i32, PasError>> + 'static {
        let call = ctx.spawn_detached(&f, vec![Value::from(x)]);
        async move { int_result(call.await?) }
    }

    /// Starts two tasks, `F(A)` and `F(B)`, and waits for both at once (each poll polls the
    /// futures not done yet): the sum of their results.
    #[pascal_function]
    pub fn spawn_apply_join(
        ctx: &mut CallCtx<'_>,
        f: PasFn<IntFunc>,
        a: i32,
        b: i32,
    ) -> impl Future<Output = Result<i32, PasError>> + 'static {
        let mut calls = [
            ctx.spawn_call(&f, vec![Value::from(a)]),
            ctx.spawn_call(&f, vec![Value::from(b)]),
        ];
        let mut got: [Option<Result<Value, PasError>>; 2] = [None, None];
        std::future::poll_fn(move |cx| {
            for (call, r) in calls.iter_mut().zip(got.iter_mut()) {
                if r.is_none()
                    && let Poll::Ready(v) = Pin::new(call).poll(cx)
                {
                    *r = Some(v);
                }
            }
            if got.iter().any(Option::is_none) {
                return Poll::Pending;
            }
            let [x, y] = std::mem::take(&mut got);
            let x = int_result(x.expect("checked above")?)?;
            let y = int_result(y.expect("checked above")?)?;
            Poll::Ready(Ok(x + y))
        })
    }

    /// A future that is not done the first time it is polled.
    struct Later(bool);

    impl Future for Later {
        type Output = ();

        fn poll(mut self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<()> {
            if !self.0 {
                self.0 = true;
                return Poll::Pending;
            }
            Poll::Ready(())
        }
    }

    /// Ends the isolate with an extension's fatal error (`docs/spec/extensions.md` 5.3).
    #[pascal_function]
    pub fn fatal_now() -> Result<(), PasError> {
        Err(PasError::Fatal {
            message: "fatal now".into(),
        })
    }

    /// The same, from a future that is not done the first time it is polled: the error comes
    /// back through the host's poll rather than the call.
    #[pascal_function]
    pub async fn fatal_later() -> Result<(), PasError> {
        Later(false).await;
        Err(PasError::Fatal {
            message: "fatal later".into(),
        })
    }

    #[pascal_function]
    pub async fn slow_add(a: i32, b: i32) -> i32 {
        Later(false).await;
        a + b
    }

    /// Models host I/O that can finish inline when the extension is called and polled.
    #[pascal_function]
    pub fn inline_or_later(ctx: &mut CallCtx<'_>, x: i32) -> impl Future<Output = i32> + 'static {
        let inline = ctx.host().inline.clone();
        let inline_at_call = inline.get();
        let mut first_poll = true;
        std::future::poll_fn(move |cx| {
            if std::mem::take(&mut first_poll) && !(inline_at_call && inline.get()) {
                cx.waker().wake_by_ref();
                return Poll::Pending;
            }
            Poll::Ready(x + 1)
        })
    }

    /// Reads the host hint after returning from a Pascal callback.
    #[pascal_function]
    pub fn apply_then_read_inline(
        ctx: &mut CallCtx<'_>,
        f: PasFn<IntFunc>,
        x: i32,
    ) -> Result<bool, PasError> {
        apply(ctx, f, x)?;
        Ok(ctx.host().inline.get())
    }

    #[pascal_function(cancel = "complete")]
    pub async fn slow_fail() -> Result<i32, PasError> {
        Later(false).await;
        Err(TestError::error("failed later"))
    }

    #[pascal_function]
    pub fn maybe_counter(make: bool) -> Option<Counter> {
        make.then(|| Counter::new(42))
    }

    #[pascal_function]
    pub fn counter_value(c: Option<PasObj<Counter>>) -> Result<i32, PasError> {
        match c {
            Some(c) => Ok(c.borrow()?.value),
            None => Ok(-1),
        }
    }

    #[pascal_function]
    pub fn new_ticket(id: i32) -> Ticket {
        Ticket(id)
    }

    #[pascal_function]
    pub fn shift_span(s: Span, by: i64) -> Span {
        Span {
            start: s.start + by,
            length: s.length,
        }
    }

    /// The spans of the runs of `c` in `s`.
    #[pascal_function]
    pub fn runs_of(s: PasStr<'_>, c: PasChar) -> Vec<Span> {
        let mut out: Vec<Span> = Vec::new();
        for (i, u) in s.units().enumerate() {
            if u != c.0 {
                continue;
            }
            match out.last_mut() {
                Some(last) if last.start + i64::from(last.length) == i as i64 => last.length += 1,
                _ => out.push(Span {
                    start: i as i64,
                    length: 1,
                }),
            }
        }
        out
    }

    #[pascal_function]
    pub fn sum_ints(a: &[i32]) -> i64 {
        a.iter().map(|&x| i64::from(x)).sum()
    }

    #[pascal_function]
    pub fn count_up(n: i32) -> Vec<i32> {
        (1..=n).collect()
    }

    #[pascal_function]
    pub fn upper_all(a: Vec<String>) -> Vec<PasString> {
        a.iter()
            .map(|s| PasString::from(s.to_uppercase()))
            .collect()
    }

    #[pascal_function]
    pub fn transpose(m: Vec<Vec<f64>>) -> Vec<Vec<f64>> {
        let cols = m.first().map_or(0, Vec::len);
        (0..cols)
            .map(|j| {
                m.iter()
                    .map(|row| row.get(j).copied().unwrap_or(0.0))
                    .collect()
            })
            .collect()
    }

    /// The bytes split at each 0.
    #[pascal_function]
    pub fn split_bytes(b: &[u8]) -> Vec<Vec<u8>> {
        b.split(|&x| x == 0).map(<[u8]>::to_vec).collect()
    }

    #[pascal_function]
    pub fn rainbow() -> Vec<Color> {
        vec![Color::Red, Color::Green, Color::Blue]
    }

    #[pascal_function]
    pub fn describe(e: Entry) -> String {
        let spans: Vec<String> = e
            .spans
            .iter()
            .map(|s| format!("{}+{}", s.start, s.length))
            .collect();
        format!(
            "{} {} {} {} {:?} {} {} {:?} [{}] {}+{} {} {} {} {} {} {} {:?}",
            e.name,
            e.size,
            e.ratio,
            e.color as i32,
            e.initial.to_char(),
            e.ok,
            e.tag.0,
            e.data,
            spans.join(" "),
            e.first.start,
            e.first.length,
            e.n1,
            e.n2,
            e.n3,
            e.n4,
            e.n5,
            e.n6,
            e.n7
        )
    }

    #[pascal_function]
    pub fn make_entries(names: &[Utf8String]) -> Vec<Entry> {
        names
            .iter()
            .enumerate()
            .map(|(i, n)| Entry {
                name: n.0.clone(),
                size: i as f64 + 0.5,
                ratio: 0.25,
                color: Color::Blue,
                initial: PasChar(u16::from(b'A') + i as u16),
                ok: i % 2 == 0,
                tag: n.clone(),
                data: vec![i as u8; i],
                spans: (0..i as i64)
                    .map(|k| Span {
                        start: k * 10,
                        length: 1,
                    })
                    .collect(),
                first: Span {
                    start: i64::MAX,
                    length: -1,
                },
                n1: 255,
                n2: -32768,
                n3: 65535,
                n4: u32::MAX,
                n5: u64::MAX,
                n6: -128,
                n7: '😀',
            })
            .collect()
    }

    /// The results of `f` on each element (copied before the calls back).
    #[pascal_function]
    pub fn map_ints(
        ctx: &mut CallCtx<'_>,
        f: PasFn<IntFunc>,
        a: &[i32],
    ) -> Result<Vec<i32>, PasError> {
        a.iter()
            .map(|&x| int_result(ctx.call(&f, vec![Value::Int(i64::from(x))])?))
            .collect()
    }

    #[pascal_function]
    pub async fn sum_later(a: Vec<i64>) -> i64 {
        Later(false).await;
        a.iter().sum()
    }

    thread_local! {
        /// What happened to the futures of [`Polls`]: dropped before done, done after the VM
        /// abandoned them (their token set), done otherwise.
        static POLLS: Cell<(i32, i32, i32)> = const { Cell::new((0, 0, 0)) };
    }

    /// A future done once it was polled `left` more times; counts how it ended in [`POLLS`] (the
    /// cancel modes of `docs/spec/tasks.md` 5.4). It wakes itself when `wake` or once its token
    /// says the VM abandoned it (so that the VM polls it again at once); otherwise the VM waits
    /// and the runner moves the clock on to the next timer.
    struct Polls {
        left: i32,
        wake: bool,
        token: Option<AbandonToken>,
        done: bool,
    }

    impl Future for Polls {
        type Output = Result<i32, PasError>;

        fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
            if self.left > 0 {
                self.left -= 1;
                if self.wake || self.token.as_ref().is_some_and(AbandonToken::is_abandoned) {
                    cx.waker().wake_by_ref();
                }
                return Poll::Pending;
            }
            self.done = true;
            let abandoned = self.token.as_ref().is_some_and(AbandonToken::is_abandoned);
            POLLS.with(|p| {
                let (d, a, c) = p.get();
                p.set(if abandoned {
                    (d, a + 1, c)
                } else {
                    (d, a, c + 1)
                });
            });
            Poll::Ready(Ok(42))
        }
    }

    impl Drop for Polls {
        fn drop(&mut self) {
            if !self.done {
                POLLS.with(|p| {
                    let (d, a, c) = p.get();
                    p.set((d + 1, a, c));
                });
            }
        }
    }

    /// Waits until polled `polls` times (cancel mode `drop`), on `target` for the warning of a
    /// long operation (none if empty).
    #[pascal_function]
    pub fn wait_polls(
        ctx: &mut CallCtx<'_>,
        polls: i32,
        target: &str,
    ) -> impl Future<Output = Result<i32, PasError>> + 'static {
        if !target.is_empty() {
            ctx.set_wait_target(target);
        }
        Polls {
            left: polls,
            wake: false,
            token: None,
            done: false,
        }
    }

    /// Waits until polled `polls` times (cancel mode `detach`).
    #[pascal_function(cancel = "detach")]
    pub fn wait_polls_detached(
        ctx: &mut CallCtx<'_>,
        polls: i32,
    ) -> impl Future<Output = Result<i32, PasError>> + 'static {
        Polls {
            left: polls,
            wake: false,
            token: Some(ctx.abandon_token()),
            done: false,
        }
    }

    /// Waits until polled `polls` times (cancel mode `complete`), taking the token that tells
    /// it was abandoned; it wakes itself while it waits when `wake`.
    #[pascal_function(cancel = "complete")]
    pub fn wait_polls_complete(
        ctx: &mut CallCtx<'_>,
        polls: i32,
        wake: bool,
    ) -> impl Future<Output = Result<i32, PasError>> + 'static {
        Polls {
            left: polls,
            wake,
            token: Some(ctx.abandon_token()),
            done: false,
        }
    }

    /// How the futures of the `WaitPolls…` functions ended so far.
    #[pascal_function]
    pub fn polls_report() -> String {
        let (d, a, c) = POLLS.with(Cell::get);
        format!("dropped {d}, done abandoned {a}, done {c}")
    }
}

const BAD_SOURCE: &str = r#"unit TestExtBad;

interface

type
  TPoint = record
    X, Y: Integer;
    Corners: array[0..1] of Integer;
  end;

  TNode = record
    Kids: TArray<TNode>;
  end;

  // Each level doubles the fields of the shape: `TWide12` has 12287 nodes, more than a shape may
  // have; `TWide10` has 3071
  TWide0 = record A: Integer; end;
  TWide1 = record A, B: TWide0; end;
  TWide2 = record A, B: TWide1; end;
  TWide3 = record A, B: TWide2; end;
  TWide4 = record A, B: TWide3; end;
  TWide5 = record A, B: TWide4; end;
  TWide6 = record A, B: TWide5; end;
  TWide7 = record A, B: TWide6; end;
  TWide8 = record A, B: TWide7; end;
  TWide9 = record A, B: TWide8; end;
  TWide10 = record A, B: TWide9; end;
  TWide11 = record A, B: TWide10; end;
  TWide12 = record A, B: TWide11; end;

  TOpen = class(TRefObject)
  public
    Count: Integer;
    procedure Run; native;
    procedure Plain;
    procedure Spin; virtual; native;
  end;

  TByRef = reference to procedure(var X: Integer);
  TArrayFunc = reference to function(const A: TArray<Integer>): Integer;

procedure Twice(var X: Integer); native;
procedure TakePoint(const P: TPoint); native;
procedure TakeByRef(const F: TByRef); native;
function MakePoint: TPoint; native;
procedure TakeObjects(const A: TArray<TRefObject>); native;
procedure TakeNode(const N: TNode); native;
procedure TakeWide(const W: TWide12); native;
procedure TakeNarrow(const W: TWide10); native;
function TakeArrays(const F: TArrayFunc): Integer; native;
procedure Same(A: Integer); overload; native;
procedure Same(A: string); overload; native;
procedure Later; forward; native;
procedure Bodied; native;
procedure Again;

implementation

procedure Hidden; forward; native;

procedure Again; native;

procedure TOpen.Plain;
begin
end;

procedure Bodied;
begin
end;

procedure Later;
begin
end;

end.
"#;

/// An extension that receives `TOSHandle` as a user's extension does: through the alias of the
/// class that `Puy.IO` names (`docs/spec/extensions.md` 7.2).
#[puy_ext::pascal_module(unit = "TestExt.OSHandle")]
mod test_ext_os_handle {
    use std::io::Write;

    use puy_ext::prelude::*;
    use puy_ext::{BorrowedOsHandle, OwnedOsHandle};

    #[pascal_class(name = "TOSHandle", unit = "Puy.IO")]
    pub type OsHandle = puy_ext::OsHandle;

    #[pascal_callback(name = "THandleProc")]
    pub type HandleProc = fn();

    fn io_error(err: std::io::Error) -> PasError {
        PasError::in_out(err.to_string(), 0)
    }

    /// A socket of our own on the same OS socket as `handle`.
    fn socket_of(handle: BorrowedOsHandle<'_>) -> Result<std::net::TcpStream, PasError> {
        match handle {
            #[cfg(unix)]
            BorrowedOsHandle::Fd(fd) => fd.try_clone_to_owned().map(Into::into).map_err(io_error),
            #[cfg(windows)]
            BorrowedOsHandle::Socket(socket) => socket
                .try_clone_to_owned()
                .map(Into::into)
                .map_err(io_error),
            #[cfg(windows)]
            BorrowedOsHandle::Handle(_) => Err(PasError::argument("not a socket")),
            #[cfg(not(any(unix, windows)))]
            BorrowedOsHandle::None(_, never) => match never {},
        }
    }

    /// Whether the handle can be borrowed.
    #[pascal_function]
    pub fn handle_open(handle: PasObj<OsHandle>) -> Result<bool, PasError> {
        Ok(handle.borrow()?.raw().is_ok())
    }

    /// Borrows the handle, raising what borrowing raises.
    #[pascal_function]
    pub fn handle_check(handle: PasObj<OsHandle>) -> Result<(), PasError> {
        handle.borrow()?.raw().map(|_| ())
    }

    /// The local port of the socket behind the borrowed handle, asked of the OS.
    #[pascal_function]
    pub fn handle_socket_port(handle: PasObj<OsHandle>) -> Result<i32, PasError> {
        let handle = handle.borrow()?;
        let raw = handle.raw()?;
        let port = socket_of(raw.get())?.local_addr().map_err(io_error)?.port();
        Ok(i32::from(port))
    }

    /// Borrows the handle, calls `f`, and tells whether the OS handle was still open after it.
    #[pascal_function]
    pub fn hold_during(
        ctx: &mut CallCtx<'_>,
        handle: PasObj<OsHandle>,
        f: PasFn<HandleProc>,
    ) -> Result<bool, PasError> {
        let handle = handle.borrow()?;
        let raw = handle.raw()?;
        ctx.call(&f, vec![])?;
        Ok(socket_of(raw.get()).is_ok())
    }

    /// Takes the handle that was handed over and writes `data` to it before closing it; false
    /// when there is nothing to take.
    #[pascal_function]
    pub fn take_and_write(handle: PasObj<OsHandle>, data: &[u8]) -> Result<bool, PasError> {
        let Some(owned) = handle.borrow_mut()?.take() else {
            return Ok(false);
        };
        let mut writer: Box<dyn Write> = match owned {
            // A file writes to a socket and to a pipe alike.
            #[cfg(unix)]
            OwnedOsHandle::Fd(fd) => Box::new(std::fs::File::from(fd)),
            #[cfg(windows)]
            OwnedOsHandle::Socket(socket) => {
                let stream = std::net::TcpStream::from(socket);
                stream.set_nonblocking(false).map_err(io_error)?;
                Box::new(stream)
            }
            #[cfg(windows)]
            OwnedOsHandle::Handle(handle) => Box::new(std::fs::File::from(handle)),
        };
        writer.write_all(data).map_err(io_error)?;
        Ok(true)
    }
}

/// An extension whose declarations break the rules of `native` (E0771–E0773).
pub static TEST_EXT_BAD: Extension = Extension {
    unit: "TestExtBad",
    source: BAD_SOURCE,
    fingerprint: fingerprint(BAD_SOURCE),
    functions: &[],
    classes: &[],
    capabilities: &[],
};

/// `Option` of value types passed as `Nullable<T>` (`docs/spec/extensions.md` 7.7): as
/// parameters and results of functions and methods, and as fields of records.
#[puy_ext::pascal_module(unit = "TestExt.Nullable")]
mod test_ext_nullable {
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
