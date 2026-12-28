//! The unit `TestExt`: the calls, the values, the exceptions, the classes and the callbacks.
//! Compiled into the test runtime (`puy-testsuite`), and into the shared library of
//! `puy-test-extension`, which the same cases run with (`tests/shared_ext.rs`).

#[puy_ext::pascal_module(unit = "TestExt")]
pub mod test_ext {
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

    /// A class without methods: a value only the routines that take it read.
    #[pascal_class(name = "TToken")]
    pub struct Token(Counter);

    /// A class whose `native` constructor takes no arguments: `T.Create` of a type parameter can
    /// call it.
    #[pascal_class(name = "TGauge")]
    pub struct Gauge(Counter);

    #[pascal_methods]
    impl Gauge {
        #[pascal_constructor]
        pub fn create() -> Self {
            Gauge(Counter::new(5))
        }

        pub fn level(&self) -> i32 {
            self.0.value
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

    thread_local! {
        /// The `Waker` of the last wait of [`Dropping`], and whether [`end_wait`] was called since.
        static WAIT_END: std::cell::RefCell<(Option<std::task::Waker>, bool)> =
            const { std::cell::RefCell::new((None, false)) };
    }

    /// Ends the wait of the function below that waits: called by what runs because it let go of
    /// something.
    #[pascal_function]
    pub fn end_wait() {
        let waker = WAIT_END.with(|w| {
            let mut w = w.borrow_mut();
            w.1 = true;
            w.0.take()
        });
        if let Some(w) = waker {
            w.wake();
        }
    }

    /// Lets go of what it holds in the poll `at` (1: the first) and waits on. Done when polled
    /// after that: whether [`end_wait`] was called by then. It wakes its task only before it lets
    /// go, so a runtime that polls it again without a wake finds out that nothing ran.
    struct Dropping<T> {
        held: Option<T>,
        at: i32,
        polls: i32,
    }

    impl<T> Dropping<T> {
        fn new(held: T, at: i32) -> Dropping<T> {
            Dropping {
                held: Some(held),
                at,
                polls: 0,
            }
        }
    }

    impl<T: Unpin> Future for Dropping<T> {
        type Output = Result<bool, PasError>;

        fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
            self.polls += 1;
            if self.polls < self.at {
                cx.waker().wake_by_ref();
            } else if self.polls == self.at {
                WAIT_END.with(|w| *w.borrow_mut() = (Some(cx.waker().clone()), false));
                self.held = None;
            } else {
                return Poll::Ready(Ok(WAIT_END.with(|w| w.borrow().1)));
            }
            Poll::Pending
        }
    }

    /// Starts a task that calls `F(X)`, drops its future in the poll `At`, which cancels the task,
    /// and waits for [`end_wait`].
    #[pascal_function]
    pub fn drop_task_in_poll(
        ctx: &mut CallCtx<'_>,
        f: PasFn<IntProc>,
        x: i32,
        at: i32,
    ) -> impl Future<Output = Result<bool, PasError>> + 'static {
        Dropping::new(ctx.spawn_call(&f, vec![Value::from(x)]), at)
    }

    /// Drops the futures [`spawn_kept`] kept in the poll `At`, and waits for [`end_wait`].
    #[pascal_function]
    pub fn drop_kept_in_poll(at: i32) -> impl Future<Output = Result<bool, PasError>> + 'static {
        Dropping::new(KEPT.with(|k| std::mem::take(&mut *k.borrow_mut())), at)
    }

    /// Lets go of the callable value [`keep_func`] kept in the poll `At`, and waits for
    /// [`end_wait`].
    #[pascal_function]
    pub fn drop_func_in_poll(at: i32) -> impl Future<Output = Result<bool, PasError>> + 'static {
        Dropping::new(KEPT_FUNC.with(|k| k.borrow_mut().take()), at)
    }

    /// [`drop_func_in_poll`] of a call that wrote a record of the log, which the program's handler
    /// gets before the call waits.
    #[pascal_function]
    pub fn log_and_drop_func(
        ctx: &mut CallCtx<'_>,
        at: i32,
    ) -> impl Future<Output = Result<bool, PasError>> + 'static {
        ctx.log(LogRecord::info("test.ext", "lets go"));
        Dropping::new(KEPT_FUNC.with(|k| k.borrow_mut().take()), at)
    }

    /// Holds the callable value [`keep_func`] kept, and lets go of it at the second poll after its
    /// caller abandoned the call (cancel mode `detach`), which is when the call is done.
    #[pascal_function(cancel = "detach")]
    pub fn hold_func_abandoned(
        ctx: &mut CallCtx<'_>,
    ) -> impl Future<Output = Result<(), PasError>> + 'static {
        let abandoned = ctx.abandon_token();
        let held = KEPT_FUNC.with(|k| k.borrow_mut().take());
        let mut polls = 0;
        std::future::poll_fn(move |cx| {
            let _held = &held;
            if abandoned.is_abandoned() {
                polls += 1;
                if polls > 1 {
                    return Poll::Ready(Ok(()));
                }
                cx.waker().wake_by_ref();
            }
            Poll::Pending
        })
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

    /// Starts a task that calls `F(X)`, and once it has the result another that calls `F` with
    /// that, `Times` in all (`ctx.tasks`): the last result.
    #[pascal_function]
    pub fn spawn_chain(
        ctx: &mut CallCtx<'_>,
        f: PasFn<IntFunc>,
        x: i32,
        times: i32,
    ) -> impl Future<Output = Result<i32, PasError>> + 'static {
        chain(ctx.tasks(), f, x, times, false)
    }

    /// [`spawn_chain`] of detached tasks, whose wait goes on without the caller (cancel mode
    /// `detach`). How it ended is kept for [`chain_report`].
    #[pascal_function(cancel = "detach")]
    pub fn spawn_chain_detach(
        ctx: &mut CallCtx<'_>,
        f: PasFn<IntFunc>,
        x: i32,
        times: i32,
    ) -> impl Future<Output = Result<i32, PasError>> + 'static {
        let run = chain(ctx.tasks(), f, x, times, true);
        async move {
            let r = run.await;
            CHAIN.with(|c| {
                *c.borrow_mut() = match &r {
                    Ok(v) => format!("{v}"),
                    Err(e) => format!("{e:?}"),
                };
            });
            r
        }
    }

    thread_local! {
        /// How the last [`spawn_chain_detach`] ended.
        static CHAIN: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    }

    /// How the last [`spawn_chain_detach`] ended.
    #[pascal_function]
    pub fn chain_report() -> String {
        CHAIN.with(|c| c.borrow().clone())
    }

    async fn chain(
        tasks: Tasks,
        f: PasFn<IntFunc>,
        mut x: i32,
        times: i32,
        detached: bool,
    ) -> Result<i32, PasError> {
        for _ in 0..times {
            let args = vec![Value::from(x)];
            let call = if detached {
                tasks.spawn_detached(&f, args)
            } else {
                tasks.spawn_call(&f, args)
            };
            x = int_result(call.await?)?;
        }
        Ok(x)
    }

    /// Starts the task of `F(X)` in the first poll and drops its future at once, which cancels the
    /// task; then a detached one of `F(X + 1)`, whose future it drops too, and which runs on. Then
    /// calls `F` with two arguments, one more than its signature takes, and waits for that.
    #[pascal_function]
    pub fn spawn_later_and_drop(
        ctx: &mut CallCtx<'_>,
        f: PasFn<IntFunc>,
        x: i32,
    ) -> impl Future<Output = Result<i32, PasError>> + 'static {
        let tasks = ctx.tasks();
        async move {
            drop(tasks.spawn_call(&f, vec![Value::from(x)]));
            drop(tasks.spawn_detached(&f, vec![Value::from(x + 1)]));
            int_result(
                tasks
                    .spawn_call(&f, vec![Value::from(1), Value::from(2)])
                    .await?,
            )
        }
    }

    /// Starts detached tasks of `F(1)`, `F(2)` and `F(3)`, the first and the last with `ctx.tasks`,
    /// in a function that does not wait.
    #[pascal_function]
    pub fn spawn_in_order(ctx: &mut CallCtx<'_>, f: PasFn<IntProc>) {
        let tasks = ctx.tasks();
        drop(tasks.spawn_detached(&f, vec![Value::from(1)]));
        drop(ctx.spawn_detached(&f, vec![Value::from(2)]));
        drop(tasks.spawn_detached(&f, vec![Value::from(3)]));
    }

    /// [`spawn_apply`] polling the task's future with a `Waker` of its own, which wakes that of the
    /// calling task.
    #[pascal_function]
    pub fn spawn_apply_own_waker(
        ctx: &mut CallCtx<'_>,
        f: PasFn<IntFunc>,
        x: i32,
    ) -> impl Future<Output = Result<i32, PasError>> + 'static {
        struct Pass(std::task::Waker);
        impl std::task::Wake for Pass {
            fn wake(self: std::sync::Arc<Self>) {
                self.0.wake_by_ref();
            }
        }
        let mut call = ctx.spawn_call(&f, vec![Value::from(x)]);
        std::future::poll_fn(move |cx| {
            let own = std::task::Waker::from(std::sync::Arc::new(Pass(cx.waker().clone())));
            let polled = Pin::new(&mut call).poll(&mut Context::from_waker(&own));
            polled.map(|r| int_result(r?))
        })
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

    /// Writes a record of the log with a field of each type, and one below the levels.
    #[pascal_function]
    pub fn log_fields(ctx: &mut CallCtx<'_>, text: &str) {
        ctx.log(LogRecord::debug("test.ext", "too low"));
        let record = LogRecord::info("test.ext", "fields")
            .field("text", text)
            .field("int", -5)
            .field("uint", u64::MAX)
            .field("double", -1.5)
            .field("single", 0.1f32)
            .field("bool", true)
            .field("none", None::<i32>)
            .group(
                "http",
                LogFields::new()
                    .field("method", "GET")
                    .group("inner", LogFields::new().field("n", 1u8)),
            );
        ctx.log(record);
    }

    /// Whether records of the level (an ordinal of `TLogLevel`) would be written for `logger`.
    #[pascal_function]
    pub fn log_is_enabled(ctx: &mut CallCtx<'_>, level: i32, logger: &str) -> bool {
        let level = match level {
            0 => LogLevel::Trace,
            1 => LogLevel::Debug,
            2 => LogLevel::Info,
            3 => LogLevel::Warn,
            _ => LogLevel::Error,
        };
        ctx.log_enabled(level, logger)
    }

    /// Writes two records and returns `x`, or fails when it is negative.
    #[pascal_function]
    pub fn log_twice(ctx: &mut CallCtx<'_>, x: i32) -> Result<i32, PasError> {
        for n in 1..=2 {
            ctx.log(LogRecord::warn("test.ext", "twice").field("n", n));
        }
        if x < 0 {
            return Err(TestError::error("negative"));
        }
        Ok(x)
    }

    /// Writes a record before and after it calls `f`.
    #[pascal_function]
    pub fn log_around(ctx: &mut CallCtx<'_>, f: PasFn<IntFunc>) -> Result<i32, PasError> {
        ctx.log(LogRecord::info("test.ext", "before"));
        let r = ctx.call(&f, vec![Value::Int(1)]);
        ctx.log(LogRecord::info("test.ext", "after"));
        int_result(r?)
    }

    /// Writes a record, then waits.
    #[pascal_function]
    pub fn log_then_wait(ctx: &mut CallCtx<'_>, x: i32) -> impl Future<Output = i32> + 'static {
        ctx.log(LogRecord::info("test.ext", "waits"));
        async move {
            Later(false).await;
            x
        }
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
    pub fn new_token(id: i32) -> Token {
        Token(Counter::new(id))
    }

    #[pascal_function]
    pub fn token_id(token: PasObj<Token>) -> Result<i32, PasError> {
        Ok(token.borrow()?.0.value)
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

    /// The bits of `a` from the last element to the first.
    #[pascal_function]
    pub fn reverse_u64(a: &[u64]) -> Vec<u64> {
        a.iter().rev().copied().collect()
    }

    #[pascal_function]
    pub fn reverse_singles(a: &[f32]) -> Vec<f32> {
        a.iter().rev().copied().collect()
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
