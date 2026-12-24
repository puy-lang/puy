//! The functions the glue (`js/puy.js`) gives the runtime: the one list of the imports of the
//! module `puy` (`docs/spec/web.md` 3). The glue's object of imports has the same names, in the
//! same sections; `check-web` compares the names and the count of the two ([`NAMES`]), and
//! checks that the runtime's `.wasm` imports nothing else (`docs/design/testing.md` 3.12).
//!
//! Only integers, floating-point numbers and bytes of the linear memory (a pointer and a length;
//! text in UTF-8) cross. A value of JavaScript stays in the glue's table of values, and the
//! runtime holds its number (`docs/design/wasm.md` 4.1).
//!
//! **Sections** (`docs/spec/web.md` 2): each feature declares its imports in its own section
//! below, between the marks, and the glue's object has the same sections. An item adds lines only
//! inside its own section, so that the items of different features do not touch the same lines.
//!
//! Outside the browser (the native build of the unit tests) the functions exist but end in
//! `unreachable!`: the code that calls them is only run in the browser.

/// Declares the imports of a section of the module `puy`: an `extern` block on
/// `wasm32-unknown-unknown`, functions of the same signatures that must not be called elsewhere,
/// and the constant `$section` with their names.
macro_rules! imports {
    (
        section $section:ident;
        $( $(#[$meta:meta])* fn $name:ident($($arg:ident: $ty:ty),* $(,)?) $(-> $ret:ty)?; )*
    ) => {
        #[doc = concat!("The names of the imports of the section `", stringify!($section), "`.")]
        pub const $section: &[&str] = &[$(stringify!($name)),*];

        #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
        #[link(wasm_import_module = "puy")]
        unsafe extern "C" {
            $( $(#[$meta])* pub fn $name($($arg: $ty),*) $(-> $ret)?; )*
        }

        $(
            $(#[$meta])*
            #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
            #[allow(unused_variables, clippy::missing_safety_doc)]
            pub unsafe extern "C" fn $name($($arg: $ty),*) $(-> $ret)? {
                unreachable!(concat!("the import `", stringify!($name), "` exists only in the browser"))
            }
        )*
    };
}

/// The names of every import, by section: what the glue's object of imports has
/// (`check-web` compares them). The runtime's `.wasm` imports only those it calls.
pub const NAMES: &[&[&str]] = &[
    CORE, FETCH, WEBSOCKET, CALL, SQLITE, SERVE, SOCKETS, CLOCK, STDIN, PROCESS, LISTENERS, PIPES,
];

// ---- core ----
imports! {
    section CORE;
    /// Writes `len` bytes of UTF-8 at `ptr` to standard output (`stream` 1) or standard error
    /// (`stream` 2). The glue hands them on line by line (`docs/spec/web.md` 4.1).
    fn puy_write(stream: u32, ptr: *const u8, len: usize);
    /// The program ended with the exit code `code`; `len` bytes at `ptr` are the reports of the
    /// end (the text also written to standard error), and `signal` the number (Linux's) of the
    /// signal that ended it (0: none). Called once, before `puy_run` returns `DONE`.
    fn puy_exit(code: u32, signal: u32, ptr: *const u8, len: usize);
    /// A fatal error of the runtime (F0001 of a panic, F0003 of a refused allocation): the text
    /// of the diagnostic. The runtime traps right after; the glue rejects the run with exit code
    /// 101 (`docs/design/wasm.md` 4.10).
    fn puy_fatal(ptr: *const u8, len: usize);
    /// A task was woken: the glue runs the isolate again soon (`docs/design/wasm.md` 4.2).
    fn puy_schedule();
    /// The operation `op` is no longer waited for: the glue stops it if it can and drops its
    /// result (`docs/design/wasm.md` 4.2).
    fn puy_cancel(op: u32);
    /// The runtime no longer holds the value `handle` of the glue's table of values.
    fn puy_release(handle: u32);
    /// `Date.now()`: milliseconds since the UNIX epoch.
    fn puy_clock_wall() -> f64;
    /// `performance.now()`: milliseconds since an arbitrary origin.
    fn puy_clock_monotonic() -> f64;
    /// Fills `len` bytes at `ptr` with `crypto.getRandomValues`; 0 on success.
    fn puy_random_fill(ptr: *mut u8, len: usize) -> u32;
    /// Writes the name of the current time zone
    /// (`Intl.DateTimeFormat().resolvedOptions().timeZone`) in UTF-8 to `ptr`, at most `cap`
    /// bytes, and returns its whole length (the runtime asks again with room for it when it is
    /// larger).
    fn puy_time_zone(ptr: *mut u8, cap: usize) -> usize;
    /// Writes `navigator.languages`, one tag per line, like [`puy_time_zone`].
    fn puy_languages(ptr: *mut u8, cap: usize) -> usize;
}
// ---- end core ----

// ---- fetch (M6-55) ----
imports! {
    section FETCH;
    /// Starts the request of the `len` bytes at `ptr` (`crate::fetch::encode_request`) with
    /// `fetch`, as the operation `op`. It completes with status 0 and the head of the response
    /// (`crate::fetch::decode_response`), or status 1 and the text of the failure; dropping it
    /// aborts the request.
    fn puy_fetch_send(op: u32, ptr: *const u8, len: usize);
    /// Reads the next piece of the body `body` (a value of the table) as the operation `op`: status
    /// 0 and the bytes (none at the end), or status 1 and the text of the failure. Dropping it
    /// cancels the body.
    fn puy_fetch_read(op: u32, body: u32);
    /// Cancels the rest of the body `body`, which the runtime no longer reads (before it
    /// releases the value).
    fn puy_fetch_close(body: u32);
}
// ---- end fetch ----

// ---- websocket (M6-56) ----
imports! {
    section WEBSOCKET;
    /// Opens `new WebSocket(url, protocols)` for the operation `op`: `url_len` bytes of UTF-8 at
    /// `url`, and the subprotocols one per line in `protocols_len` bytes at `protocols`. A
    /// message larger than `max` bytes ends the connection. Completes with status 0 and the
    /// number of the connection in the table of values (4 bytes, little-endian) followed by the
    /// subprotocol chosen, 1 and the text of the error when the browser does not take the URL or
    /// the protocols, or 2 when the connection failed (`docs/spec/web.md` 3.5).
    fn puy_ws_connect(
        op: u32,
        url: *const u8,
        url_len: usize,
        protocols: *const u8,
        protocols_len: usize,
        max: u32,
    );
    /// Sends the `len` bytes at `ptr` on the connection `handle` as one message (`text` 1: a text
    /// message of UTF-8) once no more than its limit is buffered. Completes with status 0, or 1
    /// when the connection is closing or closed (nothing sent).
    fn puy_ws_send(op: u32, handle: u32, text: u32, ptr: *const u8, len: usize);
    /// Completes with the next event of the connection `handle`: status 0 a text message and 1 a
    /// binary one (the bytes), 2 the end (the code in 2 bytes, little-endian, 1 if clean, and the
    /// reason), 3 a message over the limit (its size in 8 bytes, little-endian).
    fn puy_ws_receive(op: u32, handle: u32);
    /// Starts the closing handshake of the connection `handle` with `code` (0: none) and the
    /// reason of `len` bytes at `ptr`. `code` `u32::MAX` gives the connection up: its end comes
    /// at once (1006), also to a receive that waits.
    fn puy_ws_close(handle: u32, code: u32, ptr: *const u8, len: usize);
}
// ---- end websocket ----

// ---- call (M6-57) ----
imports! {
    section CALL;
    /// Completes the operation `op` (status 0, no bytes) once the queue of the calls from
    /// JavaScript is not empty: at once if it is not. Dropping it leaves the queue as it is.
    fn puy_call_wait(op: u32);
    /// The length of the first call of the queue in the bytes of `crate::call::decode_call` (0:
    /// the queue is empty). If it fits in the `cap` bytes at `ptr`, the glue writes it there and
    /// takes it out of the queue; else it writes nothing.
    fn puy_call_take(ptr: *mut u8, cap: usize) -> usize;
    /// Answers the call `id` with the `len` bytes at `ptr` (`crate::call::encode_reply`): status
    /// 0 a value, 1 the exception the function raised.
    fn puy_call_reply(id: u32, status: u32, ptr: *const u8, len: usize);
}
// ---- end call ----

// ---- sqlite (M6-59) ----
imports! {
    section SQLITE;
}
// ---- end sqlite ----

// ---- serve (M6-109) ----
imports! {
    section SERVE;
    /// Starts the queue of the requests of `run.network.fetch` to `port` (`docs/spec/web.md`
    /// 3.7): its number. The requests to a port without a queue are answered 503 by the glue.
    fn puy_serve_open(port: u32) -> u32;
    /// Ends the queue `lane`: the glue answers the requests in it, and the later ones, 503.
    fn puy_serve_close(lane: u32);
    /// Completes the operation `op` (status 0, no bytes) once the queue `lane` is not empty: at
    /// once if it is not; status 1 once the queue ended. Dropping it leaves the queue as it is.
    fn puy_serve_wait(op: u32, lane: u32);
    /// The length of the first request of the queue `lane` in the bytes of
    /// `crate::serve::receiver::decode_head` (0: the queue is empty). If it fits in the `cap`
    /// bytes at `ptr`, the glue writes it there and takes it out of the queue; else it writes
    /// nothing.
    fn puy_serve_take(lane: u32, ptr: *mut u8, cap: usize) -> usize;
    /// Reads the next piece of the body of the request `request` as the operation `op`: status 0
    /// and the bytes (none at the end), or 1 and the text of the failure.
    fn puy_serve_read(op: u32, request: u32);
    /// Answers the request `request` with `status` and the headers of the `len` bytes at `ptr`
    /// (`crate::serve::receiver::encode_headers`); the body follows.
    fn puy_serve_respond(request: u32, status: u32, ptr: *const u8, len: usize);
    /// Sends the `len` bytes at `ptr` as a piece of the body of the response of `request`, as the
    /// operation `op`: status 0 once the client may take more, 1 and the text when it went away.
    fn puy_serve_write(op: u32, request: u32, ptr: *const u8, len: usize);
    /// Ends the body of the response of `request`.
    fn puy_serve_finish(request: u32);
    /// Completes the operation `op` (status 0, no bytes) once the client of `request` went away
    /// (it stopped reading the body).
    fn puy_serve_closed(op: u32, request: u32);
    /// Gives up the request `request`: unanswered, the glue fails it; answered, it cuts the body
    /// of the response short.
    fn puy_serve_abandon(request: u32);
}
// ---- end serve ----

// ---- sockets (M6-109) ----
imports! {
    section SOCKETS;
    /// A listener of the network inside the page opened on `port` (`docs/spec/web.md` 3.8): the
    /// glue tells `network.onListeners`, and takes the connections of `run.network.connect` to
    /// the port.
    fn puy_sock_listen(port: u32);
    /// The listener on `port` closed: the glue fails the connections to it not taken yet.
    fn puy_sock_unlisten(port: u32);
    /// Completes the operation `op` (status 0, no bytes) once a connection of
    /// `run.network.connect` to `port` waits: at once if one does. Dropping it leaves the
    /// connections as they are.
    fn puy_sock_wait(op: u32, port: u32);
    /// Takes the first connection of `run.network.connect` to `port` that waits: the number of
    /// its streams in the table of values (0: none waits).
    fn puy_sock_take(port: u32) -> u32;
    /// Connects outside the page with `network.connect` to the address of `len` bytes of UTF-8
    /// at `ptr` and `port`, as the operation `op`: status 0 and the number of its streams (4
    /// bytes, little-endian), 1 when it was refused, 2 and the text when it gave no streams.
    fn puy_sock_connect(op: u32, ptr: *const u8, len: usize, port: u32);
    /// Resolves the name of `len` bytes of UTF-8 at `ptr` with `network.resolve`, as the
    /// operation `op`: status 0 and the addresses, one per line, 1 when it found none, or 2 and
    /// the text when it gave no array of addresses.
    fn puy_sock_resolve(op: u32, ptr: *const u8, len: usize);
    /// Reads the next piece of the streams `stream` as the operation `op`: status 0 and the bytes
    /// (none at the end), or 1 and the text of the failure.
    fn puy_sock_read(op: u32, stream: u32);
    /// Writes the `len` bytes at `ptr` to the streams `stream` as the operation `op`: status 0
    /// once written, or 1 and the text of the failure.
    fn puy_sock_write(op: u32, stream: u32, ptr: *const u8, len: usize);
    /// Ends the writing of the streams `stream` (the peer reads the end).
    fn puy_sock_shutdown(stream: u32);
    /// Closes the streams `stream`: cancels the reading and closes the writing (the peer reads the
    /// end).
    fn puy_sock_close(stream: u32);
}
// ---- end sockets ----

// ---- clock (M7-8) ----
imports! {
    section CLOCK;
    // None: the glue calls the section's exports (`crate::clock`)
}
// ---- end clock ----

// ---- stdin (M7-9) ----
imports! {
    section STDIN;
    /// The pipe of the standard input can take more of what the glue keeps, or it takes nothing
    /// any more (`crate::stdin`): the glue writes on from a task of its own (`puy_stdin_write`).
    fn puy_stdin_space();
}
// ---- end stdin ----

// ---- process (M7-78) ----
imports! {
    section PROCESS;
    /// Starts a child with `process.spawn` as the operation `op`: the request in `len` bytes at
    /// `ptr` (`crate::process::encode`). `crate::process::child_of` reads the completion.
    fn puy_proc_spawn(op: u32, ptr: *const u8, len: usize);
    /// Completes the operation `op` once the child of the number `child` has ended: status 0 and
    /// its exit code (4 bytes, little-endian), 1 and the number of the signal that ended it, or 2
    /// and the text of why its end is not known.
    fn puy_proc_wait(op: u32, child: u32);
    /// Sends the signal `number` (Linux's) to the child, or with `group` 1 to its process group.
    /// Returns 0, or 1 when it cannot be sent.
    fn puy_proc_kill(child: u32, number: i32, group: u32) -> u32;
    /// Writes to the stream of the option `stdout` (1) or `stderr` (2) as the operation `op`:
    /// status 0 once the stream has taken the bytes, or 1 when it takes none any more.
    fn puy_proc_output(op: u32, stream: u32, ptr: *const u8, len: usize);
    /// The number of processors (`navigator.hardwareConcurrency`), at least 1.
    fn puy_proc_cpus() -> u32;
}
// ---- end process ----

// ---- listeners (M7-80) ----
imports! {
    section LISTENERS;
}
// ---- end listeners ----

// ---- pipes (M7-81) ----
imports! {
    section PIPES;
}
// ---- end pipes ----

/// Text the glue writes into a buffer of the runtime ([`puy_time_zone`], [`puy_languages`]):
/// asked again with room for the whole when the first buffer is too small.
pub fn read_text(import: unsafe extern "C" fn(*mut u8, usize) -> usize) -> String {
    let mut buf = vec![0u8; 64];
    loop {
        // SAFETY: the glue writes at most `buf.len()` bytes at the pointer
        let len = unsafe { import(buf.as_mut_ptr(), buf.len()) };
        if len <= buf.len() {
            buf.truncate(len);
            return String::from_utf8_lossy(&buf).into_owned();
        }
        buf.resize(len, 0);
    }
}
