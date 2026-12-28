//! Loading a shared library and checking its registration table (`docs/spec/c-abi.md`
//! chapter 3).

use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use puy_core::diagnostics::json::JsonWriter;
use puy_core::ext::{
    Body, CancelMode, Class, ClassValue, Extension, ForeignBody, ForeignClass, Function,
    fingerprint,
};
use puy_ext_abi::*;

use super::call::{self, Library, LibraryClass};
use super::core_table::{RUNTIME, revision_of};
use super::values::{sized, slice, text};

/// A library that could not be loaded: the fatal error F0009 of the start of the program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadError {
    pub path: PathBuf,
    pub failure: LoadFailure,
}

/// Why a library could not be loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadFailure {
    /// The file cannot be read, and why.
    File(String),
    /// The system does not take it as a shared library, and what it said.
    NotLibrary(String),
    /// It does not export the entry point of the ABI.
    NoEntry,
    /// It needs a function table, or a revision of one, that the runtime does not have.
    Version(String),
    /// What is wrong with the registration table.
    Table(String),
    /// It uses what this runtime does not support yet.
    Unsupported(String),
}

impl LoadError {
    /// The code of the fatal error (`docs/spec/diagnostics.md` 4.9).
    pub const FATAL_CODE: &str = "F0009";
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "cannot load the extension `{}`: ", self.path.display())?;
        match &self.failure {
            LoadFailure::File(why) => f.write_str(why),
            LoadFailure::NotLibrary(why) => write!(f, "not a shared library of this system: {why}"),
            LoadFailure::NoEntry => write!(f, "it does not export `{PUY_ENTRY_NAME}`"),
            LoadFailure::Version(what) => write!(f, "it needs {what}"),
            LoadFailure::Table(what) => write!(f, "its registration table is broken: {what}"),
            LoadFailure::Unsupported(what) => write!(f, "{what}"),
        }
    }
}

impl std::error::Error for LoadError {}

/// A library that was loaded.
#[derive(Clone)]
struct Registered {
    /// The function tables it uses, with the revision of each
    tables: Vec<(&'static str, u32)>,
    extensions: Vec<&'static Extension>,
}

type Loaded = Result<Registered, LoadFailure>;

/// The libraries loaded, by their handle: the entry point of each is called once, however often it
/// is loaded.
static LIBRARIES: Mutex<Vec<(usize, Loaded)>> = Mutex::new(Vec::new());

/// Loads the shared library `path` and returns the extensions it registers, one for each of its
/// units. It stays loaded until the process ends. Call it before the first isolate is made.
///
/// The `source` of an extension is empty when the library does not carry its declarations: they are
/// in a file next to it, which the compiler is given.
pub fn load_extensions(path: &Path) -> Result<Vec<&'static Extension>, LoadError> {
    registered(path).map(|r| r.extensions)
}

fn registered(path: &Path) -> Result<Registered, LoadError> {
    load(path).map_err(|failure| LoadError {
        path: path.to_path_buf(),
        failure,
    })
}

/// The version of the ABI this runtime loads libraries of: the number in the name of the entry
/// point.
pub fn abi_version() -> u32 {
    PUY_ENTRY_NAME
        .strip_prefix("puy_extension_v")
        .and_then(|v| v.parse().ok())
        .expect("the entry point is named after the version")
}

/// The revision of the function table `name` that this runtime has.
pub fn table_revision(name: &str) -> Option<u32> {
    revision_of(name)
}

/// Loads the shared library `path` and describes its registration table as JSON, for the package
/// of the extension (`docs/spec/build.md` 6.9): the version of the ABI, the function tables it
/// uses, and its units with their sources, fingerprints, functions, classes and capabilities.
pub fn describe_library(path: &Path) -> Result<String, LoadError> {
    let library = registered(path)?;
    let mut w = JsonWriter::new();
    w.begin_object();
    w.field_raw("abi", &abi_version().to_string());
    w.field_array("tables");
    for (name, revision) in &library.tables {
        w.begin_object();
        w.field_string("name", name);
        w.field_raw("revision", &revision.to_string());
        w.end_object();
    }
    w.end_array().end_field();
    w.field_array("units");
    for e in &library.extensions {
        w.begin_object();
        w.field_string("name", e.unit);
        w.field_string("source", e.source);
        // Text, as a number of JSON does not hold 64 bits everywhere
        w.field_string("fingerprint", &format!("{:016x}", e.fingerprint));
        let lists: [(&str, Vec<&str>); 3] = [
            ("functions", e.functions.iter().map(|f| f.name).collect()),
            ("classes", e.classes.iter().map(|c| c.name).collect()),
            ("capabilities", e.capabilities.to_vec()),
        ];
        for (key, names) in lists {
            w.field_array(key);
            for name in names {
                w.string(name);
            }
            w.end_array().end_field();
        }
        w.end_object();
    }
    w.end_array().end_field();
    w.end_object();
    Ok(w.finish())
}

/// The extensions of the library at `path`, as [`load_extensions`] gives them, or only why not.
pub(super) fn load_file(path: &Path) -> Result<Vec<&'static Extension>, LoadFailure> {
    load(path).map(|r| r.extensions)
}

fn load(path: &Path) -> Loaded {
    let unreadable = |e: std::io::Error| {
        LoadFailure::File(match e.kind() {
            std::io::ErrorKind::NotFound => "file not found".to_string(),
            std::io::ErrorKind::PermissionDenied => "permission denied".to_string(),
            _ => e.to_string(),
        })
    };
    let file = std::fs::metadata(path).map_err(unreadable)?;
    if file.is_dir() {
        return Err(LoadFailure::File("is a directory".to_string()));
    }
    if !file.is_file() {
        // Opening a pipe would wait
        return Err(LoadFailure::File("not a regular file".to_string()));
    }
    // The loader of the system would not tell a file it may not read from one that is no library
    std::fs::File::open(path).map_err(unreadable)?;
    // A name without a directory would be looked for in the directories of the system
    let path = std::path::absolute(path).map_err(|e| LoadFailure::File(e.to_string()))?;
    let handle = os::open(&path)?;
    let mut libraries = LIBRARIES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, loaded)) = libraries.iter().find(|(h, _)| *h == handle.key()) {
        return loaded.clone();
    }
    let number = libraries.len();
    let loaded = match handle.entry() {
        // SAFETY: the entry point of the ABI, called once with what the ABI says; what it returns
        // is trusted to be a registration table
        Some(entry) => unsafe { register(entry(&raw const RUNTIME), number) },
        None => Err(LoadFailure::NoEntry),
    };
    libraries.push((handle.key(), loaded.clone()));
    loaded
}

fn broken<T>(what: impl Into<String>) -> Result<T, LoadFailure> {
    Err(LoadFailure::Table(what.into()))
}

/// The `count` items at `items`, each `size` bytes after the one before: at least as many as the
/// runtime's `T` has, which reads its own part of each.
///
/// # Safety
///
/// The items are there until the process ends.
unsafe fn items<T: Copy>(
    items: *const T,
    count: u32,
    size: u32,
    what: &str,
) -> Result<Vec<T>, LoadFailure> {
    let size = size as usize;
    if !size.is_multiple_of(8) || size < size_of::<T>() {
        return broken(format!("the size {size} of the entries of its {what}"));
    }
    if count == 0 {
        return Ok(Vec::new());
    }
    if items.is_null() || !items.is_aligned() {
        return broken(format!("the pointer to its {what}"));
    }
    // SAFETY: the caller's promise; the size keeps the alignment of the first
    Ok((0..count as usize)
        .map(|i| unsafe { items.byte_add(i * size).read() })
        .collect())
}

/// A name of the registration table (`what`): text that is not empty.
fn name(s: PuyStr, what: &str) -> Result<&'static str, LoadFailure> {
    // SAFETY: a text of the registration table, which stays until the process ends
    match unsafe { text(s) } {
        Ok("") => broken(format!("{what} has no name")),
        Ok(s) => Ok(s),
        Err(e) => broken(format!("{what} has a name with {e}")),
    }
}

/// Refuses a name that is in `seen` already, ignoring ASCII case.
fn once(seen: &mut HashSet<String>, name: &str, what: &str) -> Result<(), LoadFailure> {
    if seen.insert(name.to_ascii_lowercase()) {
        Ok(())
    } else {
        broken(format!("{what} is registered twice"))
    }
}

/// Checks the registration table `table` of the library numbered `number` and makes its units
/// extensions (3.2).
///
/// # Safety
///
/// `table` is NULL or a registration table that stays unchanged until the process ends.
unsafe fn register(table: *const PuyExtension, number: usize) -> Loaded {
    if table.is_null() {
        return broken("the entry point returned NULL");
    }
    if !table.is_aligned() {
        return broken("the pointer to it");
    }
    // The first fields alone say which revision the rest is of
    let first = std::mem::offset_of!(PuyExtension, unit_count);
    // SAFETY: a registration table starts with its size, and `sized` reads no more than that
    let (size, t) = unsafe { (table.cast::<u32>().read() as usize, sized(table)) };
    let Some(t) = t.filter(|_| size >= first) else {
        return broken(format!("its size {size}"));
    };
    // SAFETY: arrays of the registration table, here and below
    let tables = unsafe { items(t.tables, t.table_count, t.table_size, "function tables") }?;
    let mut uses_core = false;
    let mut used = Vec::with_capacity(tables.len());
    for u in &tables {
        let table = name(u.name, "a function table")?;
        match revision_of(table) {
            None => {
                return Err(LoadFailure::Version(format!(
                    "the function table `{table}`, which this runtime does not have"
                )));
            }
            Some(revision) if revision != u.revision => {
                return Err(LoadFailure::Version(format!(
                    "revision {} of the function table `{table}`, and this runtime has revision \
                     {revision}",
                    u.revision
                )));
            }
            Some(revision) => {
                uses_core |= table == PUY_CORE_NAME;
                used.push((table, revision));
            }
        }
    }
    // The revision of `core` is also that of the registration table itself
    if !uses_core {
        return broken(format!(
            "the function table `{PUY_CORE_NAME}` is not among those it uses"
        ));
    }
    if size < size_of::<PuyExtension>() {
        return broken(format!("its size {size}"));
    }
    if t.reserved != 0 || tables.iter().any(|u| u.reserved != 0) {
        return broken("a reserved field is not 0");
    }
    // SAFETY: as above
    let units = unsafe { items(t.units, t.unit_count, t.unit_size, "units") }?;
    if units.is_empty() {
        return broken("it has no units");
    }
    let library: &'static Library = Box::leak(Box::new(Library {
        number,
        start: t.isolate_start,
        end: t.isolate_end,
        classes: OnceLock::new(),
    }));
    let mut seen = HashSet::new();
    let mut classes = Vec::with_capacity(units.len());
    let extensions = units
        .iter()
        .map(|u| {
            let unit = name(u.name, "a unit")?;
            once(&mut seen, unit, &format!("the unit `{unit}`"))?;
            extension(&t, u, unit, library, &mut classes)
        })
        .collect::<Result<Vec<_>, _>>()?;
    library
        .classes
        .set(classes)
        .expect("the classes of a library are set here only");
    Ok(Registered {
        tables: used,
        extensions,
    })
}

/// The extension of the unit `u`, named `unit`, of the registration table `t`; its classes go
/// behind those of the units before it in `library_classes`.
fn extension(
    t: &PuyExtension,
    u: &PuyUnit,
    unit: &'static str,
    library: &'static Library,
    library_classes: &mut Vec<Vec<LibraryClass>>,
) -> Result<&'static Extension, LoadFailure> {
    if u.reserved != 0 {
        return broken(format!("a reserved field of the unit `{unit}` is not 0"));
    }
    // SAFETY: a text of the registration table
    let source: &'static str = match unsafe { text(u.source) } {
        Ok(s) => s,
        Err(e) => return broken(format!("the source of the unit `{unit}` has {e}")),
    };
    if !source.is_empty() && fingerprint(source) != u.fingerprint {
        return broken(format!(
            "the fingerprint of the unit `{unit}` is not that of its source"
        ));
    }
    // SAFETY: arrays of the registration table, here and below
    let defs = unsafe { items(u.functions, u.function_count, t.function_size, "functions") }?;
    let mut seen = HashSet::new();
    let mut functions = Vec::with_capacity(defs.len());
    for f in &defs {
        let name = name(f.name, &format!("a function of the unit `{unit}`"))?;
        let what = format!("the function `{unit}.{name}`");
        once(&mut seen, name, &what)?;
        functions.push(function(f, name, &what, library)?);
    }
    // SAFETY: as above
    let defs = unsafe { items(u.classes, u.class_count, t.class_size, "classes") }?;
    let mut seen = HashSet::new();
    let mut classes = Vec::with_capacity(defs.len());
    for (i, c) in defs.iter().enumerate() {
        let name = name(c.name, &format!("a class of the unit `{unit}`"))?;
        let what = format!("the class `{unit}.{name}`");
        once(&mut seen, name, &what)?;
        if c.flags & !PUY_NO_REENTRY != 0 || c.reserved != 0 {
            return broken(format!("{what} has unknown flags"));
        }
        classes.push(Class {
            name,
            holds: ClassValue::Foreign(ForeignClass {
                library: library.number,
                class: puy_class(library_classes.len() as u32, i as u32),
            }),
        });
    }
    library_classes.push(
        defs.iter()
            .map(|c| LibraryClass {
                release: c.release,
                no_reentry: c.flags & PUY_NO_REENTRY != 0,
            })
            .collect(),
    );
    // SAFETY: as above
    let Some(capabilities) = (unsafe { slice(u.capabilities, u.capability_count.into()) }) else {
        return broken(format!(
            "the pointer to the capabilities of the unit `{unit}`"
        ));
    };
    let capabilities = capabilities
        .iter()
        .map(|c| name(*c, &format!("a capability of the unit `{unit}`")))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Box::leak(Box::new(Extension {
        unit,
        source,
        fingerprint: u.fingerprint,
        functions: functions.leak(),
        classes: classes.leak(),
        capabilities: capabilities.leak(),
    })))
}

/// The function `f` (`what` in the messages).
fn function(
    f: &PuyFunctionDef,
    name: &'static str,
    what: &str,
    library: &'static Library,
) -> Result<Function, LoadFailure> {
    let Some(call) = f.call else {
        return broken(format!("{what} has no body"));
    };
    if f.flags & !(PUY_CALLS_BACK | PUY_SUSPENDS | PUY_UNWATCHED) != 0 {
        return broken(format!("{what} has unknown flags"));
    }
    let suspends = f.flags & PUY_SUSPENDS != 0;
    let cancel = match f.cancel {
        PUY_CANCEL_DROP => CancelMode::Drop,
        PUY_CANCEL_DETACH if suspends => CancelMode::Detach,
        PUY_CANCEL_COMPLETE if suspends => CancelMode::Complete,
        PUY_CANCEL_DETACH | PUY_CANCEL_COMPLETE => {
            return broken(format!("{what} has a cancel mode but does not suspend"));
        }
        _ => return broken(format!("{what} has an unknown cancel mode")),
    };
    let body = ForeignBody(Box::new(call::Function {
        library,
        call,
        suspends,
        calls_back: f.flags & PUY_CALLS_BACK != 0,
    }));
    Ok(Function {
        name,
        body: Body::Foreign(Box::leak(Box::new(body))),
        cancel,
        watch: f.flags & PUY_UNWATCHED == 0,
    })
}

/// The loader of the system. A library is never closed: the registration table and the functions
/// are pointed at until the process ends.
#[cfg(any(
    all(target_os = "linux", not(target_feature = "crt-static")),
    target_os = "macos"
))]
mod os {
    use std::ffi::{CStr, CString, c_void};
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    use puy_ext_abi::{PUY_ENTRY_NAME, PuyEntry};

    use super::LoadFailure;

    pub(super) struct Handle(*mut c_void);

    pub(super) fn open(path: &Path) -> Result<Handle, LoadFailure> {
        let name = CString::new(path.as_os_str().as_bytes())
            .expect("the path of a file that is there has no NUL");
        // SAFETY: a valid name. The initializers of the library run here: they are as trusted as
        // the rest of it
        let handle = unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        if handle.is_null() {
            return Err(LoadFailure::NotLibrary(last_error(path)));
        }
        Ok(Handle(handle))
    }

    /// What `dlopen` said of its failure on this thread, without the path.
    fn last_error(path: &Path) -> String {
        // SAFETY: the text stays until the next call of these functions on this thread
        let text = unsafe {
            let p = libc::dlerror();
            if p.is_null() {
                return "unknown error".to_string();
            }
            CStr::from_ptr(p).to_string_lossy()
        };
        let path = path.display().to_string();
        #[cfg(target_os = "macos")]
        return super::reason_of_dyld(&text, &path);
        #[cfg(not(target_os = "macos"))]
        text.strip_prefix(&format!("{path}: "))
            .unwrap_or(&text)
            .to_string()
    }

    impl Handle {
        /// The same for the same library.
        pub(super) fn key(&self) -> usize {
            self.0 as usize
        }

        /// The entry point, if the library exports it.
        pub(super) fn entry(&self) -> Option<PuyEntry> {
            let name = CString::new(PUY_ENTRY_NAME).expect("a name without NUL");
            // SAFETY: the handle of a library that is open
            let p = unsafe { libc::dlsym(self.0, name.as_ptr()) };
            // SAFETY: the symbol of this name is the entry point, by the ABI
            (!p.is_null()).then(|| unsafe { std::mem::transmute::<*mut c_void, PuyEntry>(p) })
        }
    }
}

/// Why the loader of macOS did not take the library `path`, on one line. It says
/// `dlopen(<path>, 0x0002): tried: '<path>' (<why>), '<another place>' (no such file), ...`: only
/// what it says of the file itself is of use. Other texts (a library this one needs is missing) are
/// kept but for the start.
#[cfg(any(target_os = "macos", test))]
fn reason_of_dyld(text: &str, path: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let path = path.split_whitespace().collect::<Vec<_>>().join(" ");
    let rest = text
        .strip_prefix(&format!("dlopen({path}, "))
        .and_then(|t| t.split_once("): "))
        .map_or(text.as_str(), |(_, rest)| rest);
    let own = rest
        .strip_prefix(&format!("tried: '{path}' ("))
        .and_then(|t| t.split("), '").next());
    match own {
        Some(why) => why.strip_suffix(')').unwrap_or(why).to_string(),
        None => rest.to_string(),
    }
}

/// The loader of Windows. The libraries this one needs are looked for next to it and in the folder
/// of the system only, not in the working folder or `PATH`.
#[cfg(windows)]
mod os {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use puy_ext_abi::{PUY_ENTRY_NAME, PuyEntry};
    use windows_sys::Win32::Foundation::{
        ERROR_BAD_EXE_FORMAT, ERROR_DLL_INIT_FAILED, ERROR_MOD_NOT_FOUND, ERROR_PROC_NOT_FOUND,
        HMODULE,
    };
    use windows_sys::Win32::System::Diagnostics::Debug::{
        SEM_FAILCRITICALERRORS, SetThreadErrorMode,
    };
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
        LoadLibraryExW,
    };

    use super::LoadFailure;

    pub(super) struct Handle(HMODULE);

    pub(super) fn open(path: &Path) -> Result<Handle, LoadFailure> {
        let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut mode = 0;
        // SAFETY: a full path that ends with NUL. The entry point of the DLL runs here: it is as
        // trusted as the rest of it. Without the mode, Windows could show a file it does not take
        // in a window and wait
        let (handle, error) = unsafe {
            SetThreadErrorMode(SEM_FAILCRITICALERRORS, &mut mode);
            let handle = LoadLibraryExW(
                name.as_ptr(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            );
            let error = std::io::Error::last_os_error();
            SetThreadErrorMode(mode, std::ptr::null_mut());
            (handle, error)
        };
        if handle.is_null() {
            return Err(LoadFailure::NotLibrary(reason(&error)));
        }
        Ok(Handle(handle))
    }

    /// Why Windows did not load a library. The common errors have texts of their own: those of
    /// Windows are in the language of the system, and have a place for the name.
    fn reason(error: &std::io::Error) -> String {
        let code = error.raw_os_error().unwrap_or_default();
        let known = match code as u32 {
            ERROR_BAD_EXE_FORMAT => "it is not a DLL for this CPU",
            ERROR_MOD_NOT_FOUND => "a DLL it needs was not found",
            ERROR_PROC_NOT_FOUND => "a function it needs was not found in another DLL",
            ERROR_DLL_INIT_FAILED => "its initialization failed",
            _ => return puy_host::HostError::from_io(error).fixed_text().to_string(),
        };
        format!("{known} (os error {code})")
    }

    impl Handle {
        /// The same for the same library.
        pub(super) fn key(&self) -> usize {
            self.0 as usize
        }

        /// The entry point, if the library exports it.
        pub(super) fn entry(&self) -> Option<PuyEntry> {
            let name = std::ffi::CString::new(PUY_ENTRY_NAME).expect("a name without NUL");
            // SAFETY: the handle of a library that is loaded, and a name that ends with NUL
            let p = unsafe { GetProcAddress(self.0, name.as_ptr().cast()) }?;
            // SAFETY: the symbol of this name is the entry point, by the ABI
            Some(unsafe {
                std::mem::transmute::<unsafe extern "system" fn() -> isize, PuyEntry>(p)
            })
        }
    }
}

/// An executable linked statically, which has no loader, and the systems without a target.
#[cfg(not(any(
    all(target_os = "linux", not(target_feature = "crt-static")),
    target_os = "macos",
    windows
)))]
mod os {
    use std::path::Path;

    use puy_ext_abi::PuyEntry;

    use super::LoadFailure;

    pub(super) enum Handle {}

    pub(super) fn open(_: &Path) -> Result<Handle, LoadFailure> {
        Err(LoadFailure::Unsupported(super::UNSUPPORTED.to_string()))
    }

    impl Handle {
        pub(super) fn key(&self) -> usize {
            match *self {}
        }

        pub(super) fn entry(&self) -> Option<PuyEntry> {
            match *self {}
        }
    }
}

/// Why no library is loaded.
#[cfg(not(any(
    all(target_os = "linux", not(target_feature = "crt-static")),
    target_os = "macos",
    windows
)))]
const UNSUPPORTED: &str = if cfg!(target_os = "linux") {
    "this runtime is linked statically, and loads no libraries"
} else {
    "prebuilt extensions cannot be loaded on this system"
};

#[cfg(test)]
mod tests {
    use super::*;

    // Where no library is loaded, a file that is there is refused with the reason. The loader
    // itself is tested in `puy-testsuite/tests/c_abi.rs`.
    #[cfg(not(any(
        all(target_os = "linux", not(target_feature = "crt-static")),
        target_os = "macos",
        windows
    )))]
    #[test]
    fn other_systems_say_that_they_cannot_load() {
        let file = std::env::current_exe().expect("the path of the test");
        let e = load_extensions(&file).expect_err("not loaded");
        assert_eq!(e.failure, LoadFailure::Unsupported(UNSUPPORTED.into()));
    }

    // Of what dyld says, the reason for the file itself is kept, on one line; a text of another
    // form loses its start only.
    #[test]
    fn reason_of_the_file_in_the_text_of_dyld() {
        for (text, reason) in [
            (
                "dlopen(/a b/x.dylib, 0x0002): tried: '/a b/x.dylib' (not a mach-o file), \
                 '/System/Cryptexes/OS/a b/x.dylib' (no such file)",
                "not a mach-o file",
            ),
            (
                "dlopen(/a b/x.dylib, 0x0002): tried: '/a b/x.dylib' (mach-o file, but is an \
                 incompatible architecture (have 'x86_64', need 'arm64'))",
                "mach-o file, but is an incompatible architecture (have 'x86_64', need 'arm64')",
            ),
            (
                "dlopen(/a b/x.dylib, 0x0002): Library not loaded: @rpath/y.dylib\n  Referenced \
                 from: <1> /a b/x.dylib\n  Reason: no LC_RPATH's found",
                "Library not loaded: @rpath/y.dylib Referenced from: <1> /a b/x.dylib Reason: no \
                 LC_RPATH's found",
            ),
            ("something else", "something else"),
        ] {
            assert_eq!(reason_of_dyld(text, "/a b/x.dylib"), reason);
        }
    }
}
