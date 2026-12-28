//! The OS and the process (`docs/design/stdlib.md` 3.4.1, 3.10). Shared by the native and the
//! WASI runtimes; WASI gives the fallback values of requirements §5.8 (Q62) for process ID,
//! temporary and home directories, process user and host name.

use puy_host::{HostError, Os, OsVersion, UserInfo};

/// The OS of the process.
pub struct StdOs;

fn io<T>(r: std::io::Result<T>) -> Result<T, HostError> {
    r.map_err(|e| HostError::from_io(&e))
}

fn path_text(p: std::path::PathBuf) -> String {
    p.to_string_lossy().into_owned()
}

fn process_home_dir() -> String {
    if cfg!(target_os = "wasi") {
        String::new()
    } else {
        std::env::home_dir().map(path_text).unwrap_or_default()
    }
}

fn process_env(name: &str) -> Option<String> {
    std::env::var_os(name).map(|value| value.to_string_lossy().into_owned())
}

impl Os for StdOs {
    fn process_id(&mut self) -> Result<u32, HostError> {
        Ok(if cfg!(target_os = "wasi") {
            0
        } else {
            std::process::id()
        })
    }

    fn cpu_count(&mut self) -> Result<u32, HostError> {
        // A target that cannot tell (WASI) counts as one
        Ok(std::thread::available_parallelism()
            .map_or(1, |n| u32::try_from(n.get()).unwrap_or(u32::MAX)))
    }

    fn temp_dir(&mut self) -> Result<String, HostError> {
        Ok(if cfg!(target_os = "wasi") {
            String::new()
        } else {
            path_text(std::env::temp_dir())
        })
    }

    fn home_dir(&mut self) -> Result<String, HostError> {
        Ok(process_home_dir())
    }

    fn user_info(&mut self) -> Result<UserInfo, HostError> {
        Ok(identity::user_info())
    }

    fn host_name(&mut self) -> Result<String, HostError> {
        Ok(identity::host_name())
    }

    fn executable_path(&mut self, resolve_links: bool) -> Result<String, HostError> {
        Ok(executable_path(resolve_links))
    }

    fn self_command(&mut self) -> Result<Vec<String>, HostError> {
        Ok(self_command())
    }

    fn current_dir(&mut self) -> Result<String, HostError> {
        io(std::env::current_dir()).map(path_text)
    }

    fn set_current_dir(&mut self, path: &str) -> Result<(), HostError> {
        io(std::env::set_current_dir(path))
    }

    fn os_version(&mut self) -> Result<OsVersion, HostError> {
        let (name, [major, minor, build]) = version::read();
        Ok(OsVersion {
            platform: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            name,
            major,
            minor,
            build,
        })
    }

    fn preferred_languages(&mut self) -> Result<Vec<String>, HostError> {
        Ok(puy_host::distinct_language_tags(preferred_languages()))
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn preferred_languages() -> Vec<String> {
    languages_from_env(process_env)
}

#[cfg(any(not(any(target_os = "macos", windows)), test))]
fn languages_from_env(var: impl Fn(&str) -> Option<String>) -> Vec<String> {
    for name in ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"] {
        let Some(value) = var(name).filter(|value| !value.is_empty()) else {
            continue;
        };
        return value
            .split(|ch| name == "LANGUAGE" && ch == ':')
            .map(|locale| locale.split(['.', '@']).next().unwrap_or_default())
            .filter(|locale| !matches!(*locale, "" | "C" | "POSIX"))
            .map(|locale| locale.replace('_', "-"))
            .collect();
    }
    Vec::new()
}

#[cfg(target_os = "macos")]
fn preferred_languages() -> Vec<String> {
    use std::ffi::c_void;

    #[repr(C)]
    struct CFRange {
        location: isize,
        length: isize,
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFLocaleCopyPreferredLanguages() -> *const c_void;
        fn CFArrayGetCount(array: *const c_void) -> isize;
        fn CFArrayGetValueAtIndex(array: *const c_void, index: isize) -> *const c_void;
        fn CFStringGetLength(string: *const c_void) -> isize;
        fn CFStringGetCharacters(string: *const c_void, range: CFRange, buffer: *mut u16);
        fn CFRelease(object: *const c_void);
    }

    // SAFETY: The call takes no arguments and returns an owned array or null.
    let array = unsafe { CFLocaleCopyPreferredLanguages() };
    if array.is_null() {
        return Vec::new();
    }
    // SAFETY: array is a live CFArray owned by this function.
    let count = unsafe { CFArrayGetCount(array) };
    let mut tags = Vec::new();
    for index in 0..count {
        // SAFETY: The index is in bounds and the array holds live CFStrings.
        let (string, length) = unsafe {
            let string = CFArrayGetValueAtIndex(array, index);
            (string, CFStringGetLength(string))
        };
        let mut buffer = vec![0; length as usize];
        // SAFETY: The range covers the CFString and buffer has room for its UTF-16 units.
        unsafe {
            CFStringGetCharacters(
                string,
                CFRange {
                    location: 0,
                    length,
                },
                buffer.as_mut_ptr(),
            );
        }
        tags.push(String::from_utf16_lossy(&buffer));
    }
    // SAFETY: The array was returned with ownership and is released once after copying its strings.
    unsafe { CFRelease(array) };
    tags
}

#[cfg(windows)]
fn preferred_languages() -> Vec<String> {
    use std::ptr;

    use windows_sys::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};

    let mut count = 0;
    let mut len = 0;
    // SAFETY: A null buffer and zero length ask for the size in UTF-16 units. Both outputs
    // are writable.
    let status = unsafe {
        GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, ptr::null_mut(), &mut len)
    };
    if status == 0 || len == 0 {
        return Vec::new();
    }
    let mut buffer = vec![0; len as usize];
    // SAFETY: The buffer is writable for len UTF-16 units, and both outputs are writable.
    let status = unsafe {
        GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, buffer.as_mut_ptr(), &mut len)
    };
    if status == 0 {
        return Vec::new();
    }
    buffer
        .get(..len as usize)
        .map(split_multi_sz)
        .unwrap_or_default()
}

#[cfg(any(windows, test))]
fn split_multi_sz(buffer: &[u16]) -> Vec<String> {
    buffer
        .split(|&unit| unit == 0)
        .take_while(|tag| !tag.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

/// The compressed executable the runtime was unpacked from (`docs/spec/build.md` 7.3), which
/// `GetExecutablePath` reports in place of the unpacked runtime.
static OUTER_EXECUTABLE: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// Makes `path` the executable `GetExecutablePath` reports: the compressed executable that
/// unpacked this runtime. Only the first call counts.
pub fn set_outer_executable(path: std::path::PathBuf) {
    let _ = OUTER_EXECUTABLE.set(path);
}

/// The arguments after the executable that start the running program again
/// (`docs/spec/stdlib/Puy.Runtime/README.md` 7): set by the one who starts the program, unset
/// where it cannot be started again.
static SELF_ARGUMENTS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();

/// Makes `[executable] + args` the command `TRuntime.SelfCommand` reports: `args` are what
/// follows the executable (`GetExecutablePath`) to start the running program again (`run`, the
/// entry file and `--` for `puy run`; none for a built executable). Only the first call counts;
/// without one, the command is empty.
pub fn set_self_arguments(args: Vec<String>) {
    let _ = SELF_ARGUMENTS.set(args);
}

/// `run`, `options`, the entry file `entry` made absolute from the working directory (left as
/// written when that fails) and `--`: what follows `puy` or `puy-runtime` to run the program of
/// `entry` again (`docs/spec/stdlib/Puy.Runtime/README.md` 7).
pub fn run_self_arguments(options: &[String], entry: &str) -> Vec<String> {
    let absolute = std::path::absolute(entry)
        .map_or_else(|_| entry.to_string(), |p| p.to_string_lossy().into_owned());
    std::iter::once("run".to_string())
        .chain(options.iter().cloned())
        .chain([absolute, "--".to_string()])
        .collect()
}

/// The command that starts the running program again: the executable and the arguments
/// [`set_self_arguments`] set, or empty without them or without an executable (WASI).
fn self_command() -> Vec<String> {
    let Some(args) = SELF_ARGUMENTS.get() else {
        return Vec::new();
    };
    let exe = executable_path(false);
    if exe.is_empty() {
        return Vec::new();
    }
    std::iter::once(exe).chain(args.iter().cloned()).collect()
}

#[cfg(not(target_family = "wasm"))]
use puy_unpack::executable::current_exe;
#[cfg(target_family = "wasm")]
use std::env::current_exe;

/// The executable that unpacked or handed over to this one, if one did.
#[cfg(target_os = "linux")]
pub(crate) fn outer_executable() -> Option<&'static std::path::Path> {
    OUTER_EXECUTABLE.get().map(|path| path.as_path())
}

/// The running executable as it was started: the outer one for a runtime that was unpacked.
fn running_executable() -> Option<std::path::PathBuf> {
    let outer = OUTER_EXECUTABLE.get().cloned();
    outer.or_else(|| current_exe().ok())
}

/// The folder the running executable is in, with the links to the executable followed: where its
/// files are, however it was started.
pub fn executable_folder() -> Option<std::path::PathBuf> {
    let path = running_executable()?;
    let real = std::fs::canonicalize(&path).unwrap_or(path);
    // The loader of Windows does not take every path of the form `\\?\`
    let real = match real.to_str() {
        Some(text) if cfg!(windows) => strip_verbatim(text.to_string()).into(),
        _ => real,
    };
    Some(real.parent()?.to_path_buf())
}

/// The running executable as `std::env::current_exe` reports it (the compressed executable for
/// a runtime it unpacked), or with `resolve_links` its canonical path (falling back to the
/// reported one if that fails). `''` where there is none.
fn executable_path(resolve_links: bool) -> String {
    if cfg!(target_os = "wasi") {
        return String::new();
    }
    let Some(path) = running_executable() else {
        return String::new();
    };
    if resolve_links && let Ok(real) = std::fs::canonicalize(&path) {
        return strip_verbatim(path_text(real));
    }
    path_text(path)
}

/// Removes the `\\?\` prefix Windows' canonical paths carry, for the drive and UNC forms
/// (`\\?\C:\x` to `C:\x`, `\\?\UNC\server\share` to `\\server\share`). Other text is
/// returned as it is; a canonical POSIX path never has the prefix.
fn strip_verbatim(text: String) -> String {
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{rest}");
    }
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        let bytes = rest.as_bytes();
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            return rest.to_string();
        }
    }
    text
}

#[cfg(unix)]
mod identity {
    use std::ffi::CStr;
    use std::mem::MaybeUninit;
    use std::ptr;

    use super::{UserInfo, process_env, process_home_dir};

    pub fn user_info() -> UserInfo {
        // SAFETY: getuid and getgid have no preconditions.
        let (uid, gid) = unsafe { (libc::getuid(), libc::getgid()) };
        user_info_with(uid, gid, passwd_entry, process_env, process_home_dir)
    }

    fn user_info_with(
        uid: u32,
        gid: u32,
        lookup: impl FnOnce(u32) -> Option<(String, String)>,
        env: impl Fn(&str) -> Option<String>,
        home_dir: impl FnOnce() -> String,
    ) -> UserInfo {
        let (name, home_dir) = lookup(uid).unwrap_or_else(|| {
            let name = env("USER").or_else(|| env("LOGNAME")).unwrap_or_default();
            (name, home_dir())
        });
        UserInfo {
            name,
            user_id: Some(uid),
            group_id: Some(gid),
            home_dir,
            sid: String::new(),
        }
    }

    fn passwd_entry(uid: libc::uid_t) -> Option<(String, String)> {
        // SAFETY: sysconf takes the name of a setting and has no pointer arguments.
        let hint = unsafe { libc::sysconf(libc::_SC_GETPW_R_SIZE_MAX) };
        // A negative hint means there is no fixed size.
        let mut size = usize::try_from(hint).unwrap_or(1024).max(1);
        let mut storage = Vec::<libc::c_char>::new();
        loop {
            storage.try_reserve_exact(size).ok()?;
            let mut entry = MaybeUninit::<libc::passwd>::uninit();
            let mut result = ptr::null_mut();
            // SAFETY: entry and result are writable, and the storage has room for size bytes.
            let status = unsafe {
                libc::getpwuid_r(
                    uid,
                    entry.as_mut_ptr(),
                    storage.as_mut_ptr(),
                    size,
                    &mut result,
                )
            };
            if status == libc::ERANGE {
                size = size.checked_mul(2)?;
                continue;
            }
            if status != 0 || result.is_null() {
                return None;
            }
            // SAFETY: On success result points to the initialized entry. Its name and directory
            // are NUL-terminated strings in storage and are copied before storage is dropped.
            return Some(unsafe {
                let entry = entry.assume_init();
                (
                    CStr::from_ptr(entry.pw_name).to_string_lossy().into_owned(),
                    CStr::from_ptr(entry.pw_dir).to_string_lossy().into_owned(),
                )
            });
        }
    }

    pub fn host_name() -> String {
        // Fits the Linux (64) and macOS (255) limits, including the terminator.
        let mut name = [0u8; 256];
        // SAFETY: name is writable for the supplied length.
        if unsafe { libc::gethostname(name.as_mut_ptr().cast(), name.len()) } != 0 {
            return String::new();
        }
        CStr::from_bytes_until_nul(&name)
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        // When the passwd entry is missing, USER precedes LOGNAME and the numeric IDs survive.
        #[test]
        fn missing_passwd_entry_uses_process_environment() {
            for (user, logname, expected) in [
                (Some("login"), Some("other"), "login"),
                (None, Some("other"), "other"),
                (None, None, ""),
            ] {
                let env = |name: &str| match name {
                    "USER" => user.map(str::to_owned),
                    "LOGNAME" => logname.map(str::to_owned),
                    _ => None,
                };
                let info = user_info_with(1000, 1001, |_| None, env, || "/home/fallback".into());
                assert_eq!(
                    info,
                    UserInfo {
                        name: expected.into(),
                        user_id: Some(1000),
                        group_id: Some(1001),
                        home_dir: "/home/fallback".into(),
                        sid: String::new(),
                    },
                    "USER={user:?}, LOGNAME={logname:?}"
                );
            }
        }
    }
}

#[cfg(windows)]
mod identity {
    use std::mem::{MaybeUninit, size_of};
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::ptr;
    use std::slice;

    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Globalization::lstrlenW;
    use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
    use windows_sys::Win32::System::SystemInformation::{
        ComputerNameDnsHostname, GetComputerNameExW,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    use windows_sys::Win32::System::WindowsProgramming::GetUserNameW;

    use super::{UserInfo, process_env, process_home_dir};

    pub fn user_info() -> UserInfo {
        UserInfo {
            name: user_name()
                .or_else(|| process_env("USERNAME"))
                .unwrap_or_default(),
            home_dir: process_home_dir(),
            sid: user_sid().unwrap_or_default(),
            ..UserInfo::default()
        }
    }

    fn user_name() -> Option<String> {
        // UNLEN (256) plus the terminating NUL.
        let mut name = [0u16; 257];
        let mut len = name.len() as u32;
        // SAFETY: name is writable for len UTF-16 code units, and len is writable.
        if unsafe { GetUserNameW(name.as_mut_ptr(), &mut len) } == 0 {
            return None;
        }
        // GetUserNameW includes the terminator in the reported length.
        Some(String::from_utf16_lossy(&name[..(len - 1) as usize]))
    }

    fn user_sid() -> Option<String> {
        let mut token = ptr::null_mut();
        // SAFETY: GetCurrentProcess returns a valid pseudo-handle, and token is writable.
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
            return None;
        }
        // SAFETY: OpenProcessToken returned a new handle, owned by this function.
        let token = unsafe { OwnedHandle::from_raw_handle(token) };
        let mut size = 0;
        // SAFETY: A null buffer and zero length ask for the required size in bytes.
        unsafe {
            GetTokenInformation(
                token.as_raw_handle(),
                TokenUser,
                ptr::null_mut(),
                0,
                &mut size,
            );
        }
        if (size as usize) < size_of::<TOKEN_USER>() {
            return None;
        }
        // The buffer has TOKEN_USER alignment and room for the structure and its SID.
        let mut storage = Vec::<MaybeUninit<TOKEN_USER>>::with_capacity(
            (size as usize).div_ceil(size_of::<TOKEN_USER>()),
        );
        let data = storage.as_mut_ptr().cast::<TOKEN_USER>();
        // SAFETY: data is writable for size bytes and the token has TOKEN_QUERY access.
        if unsafe {
            GetTokenInformation(
                token.as_raw_handle(),
                TokenUser,
                data.cast(),
                size,
                &mut size,
            )
        } == 0
        {
            return None;
        }
        let mut text = ptr::null_mut();
        // SAFETY: The successful call initialized TOKEN_USER and its SID in storage, which
        // remains live here. text is a writable out pointer.
        if unsafe { ConvertSidToStringSidW((*data).User.Sid, &mut text) } == 0 {
            return None;
        }
        // SAFETY: ConvertSidToStringSidW returned a NUL-terminated allocation to free with
        // LocalFree. Copy its contents before releasing it.
        let sid = unsafe {
            let sid =
                String::from_utf16_lossy(slice::from_raw_parts(text, lstrlenW(text) as usize));
            LocalFree(text.cast());
            sid
        };
        Some(sid)
    }

    pub fn host_name() -> String {
        let mut len = 0;
        // SAFETY: A null buffer and zero length ask for the required size in UTF-16 code units.
        unsafe { GetComputerNameExW(ComputerNameDnsHostname, ptr::null_mut(), &mut len) };
        if len == 0 {
            return String::new();
        }
        let mut name = vec![0u16; len as usize];
        // SAFETY: name is writable for len UTF-16 code units, and len is writable.
        if unsafe { GetComputerNameExW(ComputerNameDnsHostname, name.as_mut_ptr(), &mut len) } == 0
        {
            return String::new();
        }
        // GetComputerNameExW excludes the terminator from the length on success.
        String::from_utf16_lossy(&name[..len as usize])
    }
}

#[cfg(not(any(unix, windows)))]
mod identity {
    use super::UserInfo;

    pub fn user_info() -> UserInfo {
        UserInfo::default()
    }

    pub fn host_name() -> String {
        String::new()
    }
}

/// The first three numbers of a version text (`6.18.44-generic` → `[6, 18, 44]`); a missing or
/// unreadable part is 0.
#[cfg(any(target_os = "linux", target_os = "macos", test))]
fn version_numbers(text: &str) -> [u32; 3] {
    let mut out = [0; 3];
    for (slot, part) in out.iter_mut().zip(text.trim().split('.')) {
        let digits: &str = &part[..part.bytes().take_while(u8::is_ascii_digit).count()];
        *slot = digits.parse().unwrap_or(0);
        if digits.len() != part.len() {
            break;
        }
    }
    out
}

#[cfg(target_os = "linux")]
mod version {
    /// The distribution's name (`PRETTY_NAME` of `os-release`) and the kernel's version.
    pub fn read() -> (String, [u32; 3]) {
        let name = ["/etc/os-release", "/usr/lib/os-release"]
            .iter()
            .find_map(|p| std::fs::read_to_string(p).ok())
            .and_then(|text| pretty_name(&text))
            .unwrap_or_else(|| "Linux".to_string());
        let release = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
        (name, super::version_numbers(&release))
    }

    /// `PRETTY_NAME=…` of an `os-release` file, without its quotes.
    pub fn pretty_name(text: &str) -> Option<String> {
        let value = text.lines().find_map(|l| l.strip_prefix("PRETTY_NAME="))?;
        let value = value.trim();
        let value = value
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .or_else(|| value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
            .unwrap_or(value);
        (!value.is_empty()).then(|| value.to_string())
    }
}

#[cfg(target_os = "macos")]
mod version {
    /// `ProductVersion` of the system's version file.
    pub fn read() -> (String, [u32; 3]) {
        let text = std::fs::read_to_string("/System/Library/CoreServices/SystemVersion.plist")
            .unwrap_or_default();
        let version = plist_string(&text, "ProductVersion").unwrap_or_default();
        ("macOS".to_string(), super::version_numbers(version))
    }

    /// The `<string>` after `<key>{key}</key>` of a property list.
    fn plist_string<'a>(text: &'a str, key: &str) -> Option<&'a str> {
        let rest = &text[text.find(&format!("<key>{key}</key>"))?..];
        let start = rest.find("<string>")? + "<string>".len();
        let end = rest[start..].find("</string>")?;
        Some(rest[start..start + end].trim())
    }
}

#[cfg(windows)]
mod version {
    /// `OSVERSIONINFOW`.
    #[repr(C)]
    struct OsVersionInfo {
        size: u32,
        major: u32,
        minor: u32,
        build: u32,
        platform_id: u32,
        csd_version: [u16; 128],
    }

    #[link(name = "ntdll")]
    unsafe extern "system" {
        /// Unlike `GetVersionExW`, tells the real version whatever the manifest of the program
        /// says. Returns `STATUS_SUCCESS` (0).
        fn RtlGetVersion(info: *mut OsVersionInfo) -> i32;
    }

    pub fn read() -> (String, [u32; 3]) {
        let mut info = OsVersionInfo {
            size: std::mem::size_of::<OsVersionInfo>() as u32,
            major: 0,
            minor: 0,
            build: 0,
            platform_id: 0,
            csd_version: [0; 128],
        };
        // SAFETY: `info` is a valid `OSVERSIONINFOW` with its size set, which is all the call
        // writes to
        let status = unsafe { RtlGetVersion(&mut info) };
        let numbers = if status == 0 {
            [info.major, info.minor, info.build]
        } else {
            [0; 3]
        };
        ("Windows".to_string(), numbers)
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod version {
    /// Any other OS (WASI among them): its name and no version.
    pub fn read() -> (String, [u32; 3]) {
        let name = match std::env::consts::OS {
            "wasi" => "WASI",
            other => other,
        };
        (name.to_string(), [0; 3])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Only the first nonempty variable supplies tags. LANGUAGE alone is a list.
    #[test]
    fn locale_variables_are_read_in_preference_order() {
        for (env, expected) in [
            (
                &[("LANGUAGE", "ja_JP.UTF-8:en::fr"), ("LANG", "de_DE")][..],
                &["ja-JP", "en", "fr"][..],
            ),
            (&[("LC_ALL", "en_US"), ("LANG", "ja_JP")], &["en-US"]),
            (&[("LC_MESSAGES", "fr_FR"), ("LANG", "ja_JP")], &["fr-FR"]),
            (&[("LANGUAGE", ""), ("LANG", "ja_JP")], &["ja-JP"]),
            (&[("LANG", "en:fr")], &["en:fr"]),
            (&[], &[]),
        ] {
            let tags = languages_from_env(|name| {
                env.iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| (*value).to_owned())
            });
            assert_eq!(tags, expected, "{env:?}");
        }
    }

    // C and POSIX produce no tag, even when the selected variable takes precedence.
    #[test]
    fn neutral_locales_do_not_supply_tags() {
        for (env, expected) in [
            (&[("LC_ALL", "C"), ("LANG", "ja_JP")][..], &[][..]),
            (&[("LANG", "POSIX")], &[]),
            (&[("LANG", "C.UTF-8")], &[]),
            (&[("LANGUAGE", "C:POSIX"), ("LANG", "ja_JP")], &[]),
            (&[("LANGUAGE", "C:ja")], &["ja"]),
            (&[("LANG", "C"), ("LANGUAGE", "ja")], &["ja"]),
        ] {
            let tags = languages_from_env(|name| {
                env.iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| (*value).to_owned())
            });
            assert_eq!(tags, expected, "{env:?}");
        }
    }

    // Locale encodings and modifiers are removed while the region is retained.
    #[test]
    fn locale_suffixes_are_removed() {
        let tags = languages_from_env(|name| {
            (name == "LANGUAGE").then(|| "sr_RS@latin:en_US.ISO8859-1@euro".to_owned())
        });
        assert_eq!(tags, ["sr-RS", "en-US"]);
    }

    // Windows lists end at the first empty element or at the buffer boundary.
    #[test]
    fn windows_language_list_uses_nul_separators() {
        for (text, expected) in [
            ("en-US\0ja-JP\0\0", &["en-US", "ja-JP"][..]),
            ("\0\0", &[]),
            ("en-US\0ja-JP", &["en-US", "ja-JP"]),
            ("en-US\0\0ja-JP", &["en-US"]),
        ] {
            let buffer: Vec<u16> = text.encode_utf16().collect();
            assert_eq!(split_multi_sz(&buffer), expected, "{text:?}");
        }
    }

    // The platform's host returns language tags without relying on its configured languages.
    #[test]
    fn system_languages_have_tag_shape() {
        let tags = StdOs.preferred_languages().unwrap();
        for tag in tags {
            assert!(!tag.is_empty() && !tag.contains('_'), "{tag:?}");
        }
    }

    // The reported POSIX user ID comes from the process, even without a passwd entry.
    #[cfg(target_os = "linux")]
    #[test]
    fn user_id_matches_process_uid() {
        // SAFETY: getuid has no preconditions.
        let uid = unsafe { libc::getuid() };
        assert_eq!(StdOs.user_info().unwrap().user_id, Some(uid));
    }

    // Linux provides a host name.
    #[cfg(target_os = "linux")]
    #[test]
    fn host_name_is_available() {
        assert!(!StdOs.host_name().unwrap().is_empty());
    }

    // Both forms name the test binary itself: the reported path as std gives it, the resolved
    // one as its canonical path.
    #[cfg(any(unix, windows))]
    #[test]
    fn executable_path_names_the_running_binary() {
        let exe = std::env::current_exe().unwrap();
        assert_eq!(
            StdOs.executable_path(false).unwrap(),
            path_text(exe.clone())
        );
        let real = std::fs::canonicalize(&exe).unwrap();
        let resolved = StdOs.executable_path(true).unwrap();
        assert_eq!(std::fs::canonicalize(&resolved).unwrap(), real);
        assert!(!resolved.starts_with(r"\\?\"), "{resolved}");
    }

    // Only the verbatim drive and UNC prefixes are removed; anything else is kept as it is.
    #[test]
    fn verbatim_prefixes_are_stripped() {
        for (text, want) in [
            (r"\\?\C:\Tools\puy.exe", r"C:\Tools\puy.exe"),
            (r"\\?\UNC\server\share\puy.exe", r"\\server\share\puy.exe"),
            (r"\\?\Volume{1234}\puy.exe", r"\\?\Volume{1234}\puy.exe"),
            (r"\\?\", r"\\?\"),
            ("/usr/local/bin/puy", "/usr/local/bin/puy"),
        ] {
            assert_eq!(strip_verbatim(text.to_string()), want, "{text}");
        }
    }

    // The leading numbers of a version text are read up to the first part that is not all
    // digits; what is missing is 0.
    #[test]
    fn version_numbers_of_texts() {
        for (text, want) in [
            ("6.18.44-fc-v653\n", [6, 18, 44]),
            ("5.15.0-105-generic", [5, 15, 0]),
            ("14.5", [14, 5, 0]),
            ("10.0.22631", [10, 0, 22631]),
            ("6.1-rc2.7", [6, 1, 0]),
            ("", [0, 0, 0]),
            ("x.1", [0, 0, 0]),
        ] {
            assert_eq!(version_numbers(text), want, "{text:?}");
        }
    }

    // `PRETTY_NAME` is read with or without quotes, and a file without it has no name.
    #[cfg(target_os = "linux")]
    #[test]
    fn pretty_name_of_os_release() {
        let text = "NAME=\"Ubuntu\"\nPRETTY_NAME=\"Ubuntu 24.04.1 LTS\"\nID=ubuntu\n";
        assert_eq!(
            version::pretty_name(text).as_deref(),
            Some("Ubuntu 24.04.1 LTS")
        );
        assert_eq!(
            version::pretty_name("PRETTY_NAME=Alpine\n").as_deref(),
            Some("Alpine")
        );
        assert_eq!(
            version::pretty_name("PRETTY_NAME='Arch Linux'").as_deref(),
            Some("Arch Linux")
        );
        assert_eq!(version::pretty_name("PRETTY_NAME=\"\"\n"), None);
        assert_eq!(version::pretty_name("ID=debian\n"), None);
    }
}
