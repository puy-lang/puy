//! The exports of the Playground (`docs/spec/playground.md` 2), besides those of the browser
//! runtime it links (`puy_alloc`, `puy_start`, `puy_run`, `puy_interrupt`, …;
//! `docs/spec/web.md` 3.1).
//!
//! The glue writes the input of `puy_compile` / `puy_format` / `puy_files` /
//! `puy_project_files` / `puy_build` into a buffer of
//! `puy_alloc`, as records (`puy_runtime_web::config::records`), and reads the result the call leaves with
//! `puy_output` and `puy_output_len` until `puy_output_free` or the next call.

use std::cell::RefCell;

use puy_runtime_web::config::{records, write_record};

/// Input: the path of the program to compile (UTF-8).
const IN_ENTRY: u8 = 1;
/// Input: a source file: the length of its path (4 bytes, little-endian), its path (UTF-8,
/// `/` between the parts) and its bytes.
const IN_FILE: u8 = 2;
/// Input of `puy_compile`: compile in release, for the project of this name (UTF-8).
const IN_RELEASE: u8 = 3;
/// Input of `puy_project_files` and `puy_build`: the name of the project (UTF-8).
const IN_NAME: u8 = 4;
/// Input of `puy_build`: the target (UTF-8).
const IN_TARGET: u8 = 5;
/// Input of `puy_build` for a native target: the length (8 bytes, little-endian) and the SHA-256
/// (32 bytes) of the runtime unpacked.
const IN_RUNTIME: u8 = 6;

/// Output: the diagnostics (`puy.diagnostics/1`, UTF-8).
const OUT_DIAGNOSTICS: u8 = 1;
/// Output: the module (`.puyc`).
const OUT_MODULE: u8 = 2;
/// Output: the formatted source (UTF-8).
const OUT_TEXT: u8 = 3;
/// Output: a file of the project or of the Build, in the form of [`IN_FILE`].
const OUT_FILE: u8 = 4;
/// Output of `puy_project_files` and `puy_build`: why the files could not be made (UTF-8).
const OUT_MESSAGE: u8 = 5;

/// `puy_compile` / `puy_format`: the output has a module / the formatted text. `puy_files`: the
/// files are put. `puy_project_files` / `puy_build`: the output has the files.
const DONE: i32 = 0;
/// `puy_compile` / `puy_format`: the output has only the diagnostics. `puy_files`: the files
/// cannot be put in one tree. `puy_project_files` / `puy_build`: the output has only the message.
const REFUSED: i32 = 1;

thread_local! {
    static OUTPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// The input of a call: the entry, the files, the package of a compilation in release, the name
/// of a project, and the target and the runtime of a Build.
struct Input {
    entry: Option<String>,
    files: Vec<(String, Vec<u8>)>,
    release: Option<String>,
    name: Option<String>,
    target: Option<String>,
    runtime: Option<(u64, [u8; 32])>,
}

impl Input {
    /// Takes the file `path` of the input, which the glue writes.
    fn take(&mut self, path: &str) -> Vec<u8> {
        self.take_if_given(path)
            .unwrap_or_else(|| panic!("the glue writes the file {path}"))
    }

    /// Takes the file `path` of the input, if it is there.
    fn take_if_given(&mut self, path: &str) -> Option<Vec<u8>> {
        let at = self.files.iter().position(|(p, _)| p == path)?;
        Some(self.files.swap_remove(at).1)
    }

    /// Takes the files of the browser runtime of the output of `web` (`crate::WebRuntime`).
    fn take_web_runtime(&mut self, runtime: Vec<u8>) -> crate::WebRuntime {
        crate::WebRuntime {
            runtime,
            unpacker: self.take("puy-stub.wasm"),
            glue: text(self.take("puy.js")),
            page: text(self.take("index.html")),
        }
    }

    /// Takes the pages of the project (the files whose path starts with `web/`), with their
    /// paths under `web/`, in the order the glue wrote them.
    fn take_pages(&mut self) -> Vec<(String, Vec<u8>)> {
        let (pages, rest) = std::mem::take(&mut self.files)
            .into_iter()
            .partition::<Vec<_>, _>(|(path, _)| path.starts_with("web/"));
        self.files = rest;
        pages
            .into_iter()
            .map(|(path, bytes)| (path["web/".len()..].to_string(), bytes))
            .collect()
    }
}

/// `bytes` as text (what is not UTF-8 replaced with U+FFFD).
fn text(bytes: Vec<u8>) -> String {
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Reads the records of the input. The glue and the Playground disagree when this fails (a
/// panic, which the hook reports as F0001).
fn input(bytes: &[u8]) -> Input {
    let mut input = Input {
        entry: None,
        files: Vec::new(),
        release: None,
        name: None,
        target: None,
        runtime: None,
    };
    for (tag, data) in records(bytes).expect("the glue writes whole records") {
        match tag {
            IN_ENTRY => input.entry = Some(String::from_utf8_lossy(data).into_owned()),
            IN_FILE => {
                let (len, rest) = data
                    .split_first_chunk::<4>()
                    .expect("a file record starts with the length of its path");
                let (path, bytes) = rest.split_at(u32::from_le_bytes(*len) as usize);
                input
                    .files
                    .push((String::from_utf8_lossy(path).into_owned(), bytes.to_vec()));
            }
            IN_RELEASE => input.release = Some(String::from_utf8_lossy(data).into_owned()),
            IN_NAME => input.name = Some(String::from_utf8_lossy(data).into_owned()),
            IN_TARGET => input.target = Some(String::from_utf8_lossy(data).into_owned()),
            IN_RUNTIME => {
                let (len, sha256) = data
                    .split_first_chunk::<8>()
                    .expect("the runtime record starts with the length");
                input.runtime = Some((
                    u64::from_le_bytes(*len),
                    sha256
                        .try_into()
                        .expect("the runtime record ends with the SHA-256"),
                ));
            }
            _ => panic!("unknown record {tag} of the input"),
        }
    }
    input
}

/// Takes the `len` bytes at `ptr` from `puy_alloc`, and sets the panic hook.
///
/// # Safety
///
/// `ptr` and `len` are those of one `puy_alloc`.
unsafe fn take_input(ptr: *mut u8, len: usize) -> Input {
    puy_runtime_web::set_panic_hook();
    // SAFETY: the caller's
    let bytes = unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)) };
    input(&bytes)
}

/// Compiles the program of the input (records: the entry, then the files, and the name of the
/// project when compiling in release): [`DONE`] with the diagnostics and the module, or [`REFUSED`] with the
/// diagnostics. Takes the buffer.
///
/// # Safety
///
/// `ptr` and `len` are those of one `puy_alloc`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn puy_compile(ptr: *mut u8, len: usize) -> i32 {
    let input = unsafe { take_input(ptr, len) };
    let entry = input.entry.expect("the glue writes the entry");
    let release = input.release.map(|project| crate::Release { project });
    leave_compiled(crate::compile_with(&entry, input.files, release.as_ref()))
}

/// Compiles the program that exports and imports the projects (`crate::PROJECT_TOOL`), as
/// `puy_compile` does. Takes no input.
#[unsafe(no_mangle)]
pub extern "C" fn puy_compile_tool() -> i32 {
    puy_runtime_web::set_panic_hook();
    leave_compiled(crate::compile_tool())
}

/// Leaves the output of a compilation: [`DONE`] with the diagnostics and the module, or
/// [`REFUSED`] with the diagnostics.
fn leave_compiled(out: crate::Compiled) -> i32 {
    let mut bytes = Vec::new();
    write_record(&mut bytes, OUT_DIAGNOSTICS, out.diagnostics.as_bytes());
    let code = match &out.module {
        Some(module) => {
            write_record(&mut bytes, OUT_MODULE, module);
            DONE
        }
        None => REFUSED,
    };
    OUTPUT.set(bytes);
    code
}

/// The files of the zip of a project besides its sources, data and pages
/// (`crate::project_files`): the input has the name of the project, its program as the entry,
/// its pages (the files `web/…`) and, for the `dist/` of the zip, the files `puy-runtime.wasm`
/// (compressed), `puy-stub.wasm`, `puy.js`, `index.html`, `standalone.html` and `program.puyc`
/// (all or none). Leaves the files (records [`OUT_FILE`])
/// and returns [`DONE`], or leaves why they cannot be made ([`OUT_MESSAGE`]) and returns
/// [`REFUSED`]. Takes the buffer.
///
/// # Safety
///
/// `ptr` and `len` are those of one `puy_alloc`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn puy_project_files(ptr: *mut u8, len: usize) -> i32 {
    let mut input = unsafe { take_input(ptr, len) };
    let name = input.name.take().expect("the glue writes the name");
    let main = input.entry.take().expect("the glue writes the program");
    let pages = input.take_pages();
    let web = input
        .take_if_given("puy-runtime.wasm")
        .map(|runtime| crate::WebFiles {
            runtime: input.take_web_runtime(runtime),
            standalone: text(input.take("standalone.html")),
            program: input.take("program.puyc"),
        });
    assert!(
        input.files.is_empty(),
        "the glue writes only the files of dist/ and the pages"
    );
    leave_files(crate::project_files(&name, &main, web.as_ref(), &pages))
}

/// Builds the program of the project (`crate::build_web`, `crate::build_native`;
/// `docs/spec/playground.md` 10): the input has the name of the project, its program as the
/// entry, the target and the file `program.puyc` (compiled in release), and for `web` the files
/// `puy-runtime.wasm` (compressed), `puy-stub.wasm`, `puy.js` and `index.html` (with the pages of
/// the project, the files `web/…`, which are copied to the folder; with `standalone.html` for
/// `web-standalone`: the one page that opens from `file://`, which takes no pages), for a native
/// target the files `puy-runtime.zst` and `puy-stub` (unpacked) and the record of the runtime
/// ([`IN_RUNTIME`]). Leaves the files (records [`OUT_FILE`]: the folder of `web`, or the one
/// executable) and returns [`DONE`], or leaves why they cannot be made ([`OUT_MESSAGE`]) and
/// returns [`REFUSED`]. Takes the buffer.
///
/// # Safety
///
/// `ptr` and `len` are those of one `puy_alloc`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn puy_build(ptr: *mut u8, len: usize) -> i32 {
    let mut input = unsafe { take_input(ptr, len) };
    let name = input.name.take().expect("the glue writes the name");
    let main = input.entry.take().expect("the glue writes the program");
    let target = input.target.take().expect("the glue writes the target");
    let program = input.take("program.puyc");
    let built = if target == "web" {
        let runtime = input.take("puy-runtime.wasm");
        let web = input.take_web_runtime(runtime);
        let pages = input.take_pages();
        crate::build_web(&main, &program, &web, &pages)
    } else if target == "web-standalone" {
        let runtime = input.take("puy-runtime.wasm");
        let web = input.take_web_runtime(runtime);
        let standalone = text(input.take("standalone.html"));
        crate::build_standalone(&main, &program, &web, &standalone).map(|file| vec![file])
    } else {
        let (length, sha256) = input
            .runtime
            .take()
            .expect("the glue writes the runtime of a native target");
        let runtime = crate::NativeRuntime {
            packed: input.take("puy-runtime.zst"),
            length,
            sha256,
            stub: input.take("puy-stub"),
        };
        crate::build_native(&target, &name, &main, &program, &runtime).map(|file| vec![file])
    };
    assert!(
        input.files.is_empty(),
        "the glue writes only the files of the target"
    );
    leave_files(built)
}

/// Leaves the files of `made` (records [`OUT_FILE`]) and returns [`DONE`], or why they could not
/// be made ([`OUT_MESSAGE`]) and returns [`REFUSED`].
fn leave_files(made: Result<Vec<(String, Vec<u8>)>, String>) -> i32 {
    let mut bytes = Vec::new();
    let code = match made {
        Ok(files) => {
            for (path, data) in files {
                let mut record = (path.len() as u32).to_le_bytes().to_vec();
                record.extend_from_slice(path.as_bytes());
                record.extend_from_slice(&data);
                write_record(&mut bytes, OUT_FILE, &record);
            }
            DONE
        }
        Err(why) => {
            write_record(&mut bytes, OUT_MESSAGE, why.as_bytes());
            REFUSED
        }
    };
    OUTPUT.set(bytes);
    code
}

/// Formats the one file of the input: [`DONE`] with the diagnostics and the text, or
/// [`REFUSED`] with the diagnostics. Takes the buffer.
///
/// # Safety
///
/// `ptr` and `len` are those of one `puy_alloc`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn puy_format(ptr: *mut u8, len: usize) -> i32 {
    let input = unsafe { take_input(ptr, len) };
    let (path, source) = input
        .files
        .into_iter()
        .next()
        .expect("the glue writes the file");
    let out = crate::format(&path, source);
    let mut bytes = Vec::new();
    write_record(&mut bytes, OUT_DIAGNOSTICS, out.diagnostics.as_bytes());
    let code = match &out.text {
        Some(text) => {
            write_record(&mut bytes, OUT_TEXT, text.as_bytes());
            DONE
        }
        None => REFUSED,
    };
    OUTPUT.set(bytes);
    code
}

/// Hands the next run of this instance (`puy_start`) a file system in memory with the files of
/// the input (records of files only; `docs/spec/web.md` 6.1, `docs/spec/playground.md` 3.3): its
/// times come from the wall clock, and every isolate of the run sees the same tree. The network
/// of the run is the one of the glue's option `network` (`docs/spec/web.md` 6.2), which the
/// Worker gives so that the preview of the Playground opens its servers
/// (`docs/spec/playground.md` 6.10). The glue calls it before `puy_start` when `start` has
/// `files`, after it set the network. Takes the buffer. Returns [`DONE`], or
/// [`REFUSED`] when the files cannot be put in one tree (an empty path, a file under a file): the
/// caller's mistake, which the glue reports without starting the program.
///
/// # Safety
///
/// `ptr` and `len` are those of one `puy_alloc`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn puy_files(ptr: *mut u8, len: usize) -> i32 {
    let input = unsafe { take_input(ptr, len) };
    assert!(input.entry.is_none(), "the files of a run have no entry");
    let fs = puy_runtime_web::memory_fs();
    if crate::put_files(&fs, input.files).is_err() {
        return REFUSED;
    }
    puy_runtime_web::use_host_set(puy_runtime_web::host_set_with_fs(move || {
        Box::new(fs.clone())
    }));
    DONE
}

/// Where the output of the last call starts.
#[unsafe(no_mangle)]
pub extern "C" fn puy_output() -> *const u8 {
    OUTPUT.with_borrow(|o| o.as_ptr())
}

/// The length of the output of the last call.
#[unsafe(no_mangle)]
pub extern "C" fn puy_output_len() -> usize {
    OUTPUT.with_borrow(Vec::len)
}

/// Frees the output of the last call.
#[unsafe(no_mangle)]
pub extern "C" fn puy_output_free() {
    OUTPUT.set(Vec::new());
}
