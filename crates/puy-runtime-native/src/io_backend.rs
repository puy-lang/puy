use std::ffi::OsStr;
use std::sync::Mutex;

use puy_host::IoBackend;

pub const IO_BACKEND_VAR: &str = "PUY_IO_BACKEND";

const EXPLICIT_BACKENDS: [IoBackend; 5] = [
    IoBackend::Epoll,
    IoBackend::Kqueue,
    IoBackend::Iocp,
    IoBackend::Poll,
    IoBackend::Select,
];

/// The name of the backend as `PUY_IO_BACKEND` takes it.
pub(crate) fn backend_name(backend: IoBackend) -> &'static str {
    match backend {
        IoBackend::Epoll => "epoll",
        IoBackend::Kqueue => "kqueue",
        IoBackend::Iocp => "iocp",
        IoBackend::Poll => "poll",
        IoBackend::Select => "select",
        IoBackend::Unavailable => "unavailable",
    }
}

/// How to choose the backend for new reactors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IoBackendSetting {
    #[default]
    Auto,
    Backend(IoBackend),
}

static IO_BACKEND: Mutex<IoBackendSetting> = Mutex::new(IoBackendSetting::Auto);

/// Sets the backend for reactors created from now on. Existing reactors keep their backend.
pub fn set_io_backend(setting: IoBackendSetting) -> Result<(), String> {
    selected_backend(setting)?;
    *IO_BACKEND.lock().unwrap_or_else(|e| e.into_inner()) = setting;
    Ok(())
}

#[cfg(not(target_family = "wasm"))]
pub(crate) fn current_setting() -> IoBackendSetting {
    *IO_BACKEND.lock().unwrap_or_else(|e| e.into_inner())
}

/// Parses and checks the setting before the runtime starts (F0006).
pub fn io_backend_setting(value: Option<&OsStr>) -> Result<Option<IoBackendSetting>, String> {
    let Some(value) = value else {
        return Ok(None);
    };
    let setting = parse_io_backend(value)?;
    selected_backend(setting)?;
    Ok(Some(setting))
}

/// Parses the name of a backend, without checking that this OS has it (F0006 for a name that is
/// not one).
pub(crate) fn parse_io_backend(value: &OsStr) -> Result<IoBackendSetting, String> {
    if value == "auto" {
        return Ok(IoBackendSetting::Auto);
    }
    if let Some(backend) = EXPLICIT_BACKENDS
        .into_iter()
        .find(|&backend| value == backend_name(backend))
    {
        return Ok(IoBackendSetting::Backend(backend));
    }
    let mut names: Vec<_> = std::iter::once("auto")
        .chain(EXPLICIT_BACKENDS.map(backend_name))
        .collect();
    let last = names
        .pop()
        .expect("the list includes auto and explicit backends");
    Err(crate::settings::invalid_setting(
        IO_BACKEND_VAR,
        format!(
            "unknown backend `{}` (expected {} or {last})",
            value.to_string_lossy(),
            names.join(", ")
        ),
    ))
}

pub(crate) fn selected_backend(setting: IoBackendSetting) -> Result<IoBackend, String> {
    let automatic = if cfg!(target_family = "wasm") {
        IoBackend::Unavailable
    } else if cfg!(any(
        target_os = "linux",
        target_os = "android",
        target_os = "illumos",
        target_os = "redox"
    )) {
        IoBackend::Epoll
    } else if cfg!(any(
        target_vendor = "apple",
        target_os = "dragonfly",
        target_os = "freebsd",
        target_os = "netbsd",
        target_os = "openbsd"
    )) {
        IoBackend::Kqueue
    } else if cfg!(windows) {
        IoBackend::Iocp
    } else if cfg!(target_os = "solaris") {
        // The event ports selector has no corresponding public value.
        IoBackend::Unavailable
    } else {
        // Mio uses poll on other targets it supports.
        IoBackend::Poll
    };
    let IoBackendSetting::Backend(requested) = setting else {
        return Ok(automatic);
    };
    let available = match requested {
        IoBackend::Epoll | IoBackend::Kqueue | IoBackend::Iocp => requested == automatic,
        IoBackend::Poll => cfg!(all(unix, not(target_family = "wasm"))),
        IoBackend::Select => cfg!(all(any(unix, windows), not(target_family = "wasm"))),
        IoBackend::Unavailable => false,
    };
    if available {
        return Ok(requested);
    }
    let name = backend_name(requested);
    Err(crate::settings::invalid_setting(
        IO_BACKEND_VAR,
        format!("`{name}` is not available on this OS"),
    ))
}
