//! The function table `file` (`docs/spec/c-abi.md` 8.6): the files of the program, as
//! `CallCtx::files` gives them to an extension linked in. Each operation is a wait of the runtime.

use std::ffi::c_void;

use puy_core::ext::{FileOp, FileRequest};
use puy_ext_abi::*;

use super::call::State;
use super::core_table::reference_of;
use super::task_table::{failed, starts, wait_for};
use super::values;

pub(super) static FILES: PuyFiles = PuyFiles {
    size: size_of::<PuyFiles>() as u32,
    revision: PUY_FILE_REVISION,
    open,
    read,
    write,
    seek,
    file_size,
    set_size,
    flush,
    close,
    read_all,
    write_all,
    info,
    list,
    create_dir,
    remove_dir,
    remove_file,
    rename,
    copy,
    set_time,
    set_read_only,
    canonicalize,
};

/// What an extension gave that is not valid.
type Wrong = String;

/// Starts the operation `op`, which `fill` completes with what the extension gave: when that is
/// wrong, the isolate ends with the fatal error.
///
/// # Safety
///
/// `isolate` is the pointer the extension was given.
unsafe fn start(
    isolate: *mut PuyIsolate,
    op: FileOp,
    fill: impl FnOnce(&State, &mut FileRequest) -> Result<(), Wrong>,
) -> *const PuyWait {
    // SAFETY: the caller's promise
    let state = unsafe { State::from_ptr(isolate) };
    if !starts(state) {
        return std::ptr::null();
    }
    let mut request = FileRequest::new(op);
    if let Err(wrong) = fill(state, &mut request) {
        return failed(
            state,
            format!("the extension gave a file operation {wrong}"),
        );
    }
    let work = state.with_ctx(|ctx| ctx.files().start(request));
    wait_for(Box::pin(work.expect("a function or a `poll` runs")))
}

/// The path an extension gives.
///
/// # Safety
///
/// It is NULL or a text of the extension.
unsafe fn path_of(path: *const PuyStr) -> Result<String, Wrong> {
    // SAFETY: the caller's promise
    match unsafe { path.as_ref() } {
        // SAFETY: as above
        Some(p) => unsafe { values::text(*p) }
            .map(str::to_string)
            .map_err(|_| "a path that is not valid UTF-8".to_string()),
        None => Err("a path that is NULL".to_string()),
    }
}

/// The bytes an extension gives.
///
/// # Safety
///
/// There are `len` bytes at `bytes`.
unsafe fn bytes_of(bytes: *const c_void, len: u64) -> Result<Vec<u8>, Wrong> {
    // SAFETY: the caller's promise
    unsafe { values::slice(bytes.cast::<u8>(), len) }
        .map(<[u8]>::to_vec)
        .ok_or_else(|| "bytes with a pointer or a length that is not valid".to_string())
}

/// One of the numbers `0..=last` that `what` can be.
fn one_of(n: u32, last: u32, what: &str) -> Result<i64, Wrong> {
    if n <= last {
        Ok(i64::from(n))
    } else {
        Err(format!("the unknown {what} {n}"))
    }
}

/// A size or a count as the file system takes it: past its numbers, the largest.
fn number(n: u64) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

unsafe extern "C" fn open(
    isolate: *mut PuyIsolate,
    path: *const PuyStr,
    mode: u32,
) -> *const PuyWait {
    // SAFETY: what the extension gives is as the ABI says
    unsafe {
        start(isolate, FileOp::Open, |_, r| {
            r.path = path_of(path)?;
            r.number = one_of(mode, PUY_FILE_CREATE, "mode")?;
            Ok(())
        })
    }
}

unsafe extern "C" fn read(isolate: *mut PuyIsolate, file: u64, count: u64) -> *const PuyWait {
    // SAFETY: what the extension gives is as the ABI says
    unsafe {
        start(isolate, FileOp::Read, |state, r| {
            r.file = Some(reference_of(state, file, "read"));
            r.number = number(count.min(i32::MAX as u64));
            Ok(())
        })
    }
}

unsafe extern "C" fn write(
    isolate: *mut PuyIsolate,
    file: u64,
    bytes: *const c_void,
    len: u64,
) -> *const PuyWait {
    // SAFETY: what the extension gives is as the ABI says
    unsafe {
        start(isolate, FileOp::Write, |state, r| {
            r.file = Some(reference_of(state, file, "write"));
            r.bytes = bytes_of(bytes, len)?;
            Ok(())
        })
    }
}

unsafe extern "C" fn seek(
    isolate: *mut PuyIsolate,
    file: u64,
    offset: i64,
    origin: u32,
) -> *const PuyWait {
    // SAFETY: what the extension gives is as the ABI says
    unsafe {
        start(isolate, FileOp::Seek, |state, r| {
            r.file = Some(reference_of(state, file, "seek"));
            r.number = offset;
            r.second = one_of(origin, PUY_SEEK_END, "origin")?;
            Ok(())
        })
    }
}

unsafe extern "C" fn file_size(isolate: *mut PuyIsolate, file: u64) -> *const PuyWait {
    // SAFETY: what the extension gives is as the ABI says
    unsafe {
        start(isolate, FileOp::Size, |state, r| {
            r.file = Some(reference_of(state, file, "file_size"));
            Ok(())
        })
    }
}

unsafe extern "C" fn set_size(isolate: *mut PuyIsolate, file: u64, size: u64) -> *const PuyWait {
    // SAFETY: what the extension gives is as the ABI says
    unsafe {
        start(isolate, FileOp::SetSize, |state, r| {
            r.file = Some(reference_of(state, file, "set_size"));
            r.number = number(size);
            Ok(())
        })
    }
}

unsafe extern "C" fn flush(isolate: *mut PuyIsolate, file: u64) -> *const PuyWait {
    // SAFETY: what the extension gives is as the ABI says
    unsafe {
        start(isolate, FileOp::Flush, |state, r| {
            r.file = Some(reference_of(state, file, "flush"));
            Ok(())
        })
    }
}

unsafe extern "C" fn close(isolate: *mut PuyIsolate, file: u64) -> *const PuyWait {
    // SAFETY: what the extension gives is as the ABI says
    unsafe {
        start(isolate, FileOp::Close, |state, r| {
            r.file = Some(reference_of(state, file, "close"));
            Ok(())
        })
    }
}

unsafe extern "C" fn read_all(isolate: *mut PuyIsolate, path: *const PuyStr) -> *const PuyWait {
    // SAFETY: what the extension gives is as the ABI says
    unsafe {
        start(isolate, FileOp::ReadAll, |_, r| {
            r.path = path_of(path)?;
            Ok(())
        })
    }
}

unsafe extern "C" fn write_all(
    isolate: *mut PuyIsolate,
    path: *const PuyStr,
    bytes: *const c_void,
    len: u64,
) -> *const PuyWait {
    // SAFETY: what the extension gives is as the ABI says
    unsafe {
        start(isolate, FileOp::WriteAll, |_, r| {
            r.path = path_of(path)?;
            r.bytes = bytes_of(bytes, len)?;
            Ok(())
        })
    }
}

unsafe extern "C" fn info(
    isolate: *mut PuyIsolate,
    path: *const PuyStr,
    follow_link: u32,
) -> *const PuyWait {
    // SAFETY: what the extension gives is as the ABI says
    unsafe {
        start(isolate, FileOp::Info, |_, r| {
            r.path = path_of(path)?;
            r.number = one_of(follow_link, 1, "flag")?;
            Ok(())
        })
    }
}

unsafe extern "C" fn list(isolate: *mut PuyIsolate, path: *const PuyStr) -> *const PuyWait {
    // SAFETY: what the extension gives is as the ABI says
    unsafe {
        start(isolate, FileOp::List, |_, r| {
            r.path = path_of(path)?;
            Ok(())
        })
    }
}

unsafe extern "C" fn create_dir(
    isolate: *mut PuyIsolate,
    path: *const PuyStr,
    recursive: u32,
) -> *const PuyWait {
    // SAFETY: what the extension gives is as the ABI says
    unsafe {
        start(isolate, FileOp::CreateDir, |_, r| {
            r.path = path_of(path)?;
            r.number = one_of(recursive, 1, "flag")?;
            Ok(())
        })
    }
}

unsafe extern "C" fn remove_dir(isolate: *mut PuyIsolate, path: *const PuyStr) -> *const PuyWait {
    // SAFETY: what the extension gives is as the ABI says
    unsafe {
        start(isolate, FileOp::RemoveDir, |_, r| {
            r.path = path_of(path)?;
            Ok(())
        })
    }
}

unsafe extern "C" fn remove_file(isolate: *mut PuyIsolate, path: *const PuyStr) -> *const PuyWait {
    // SAFETY: what the extension gives is as the ABI says
    unsafe {
        start(isolate, FileOp::RemoveFile, |_, r| {
            r.path = path_of(path)?;
            Ok(())
        })
    }
}

unsafe extern "C" fn rename(
    isolate: *mut PuyIsolate,
    path: *const PuyStr,
    new_path: *const PuyStr,
) -> *const PuyWait {
    // SAFETY: what the extension gives is as the ABI says
    unsafe {
        start(isolate, FileOp::Rename, |_, r| {
            r.path = path_of(path)?;
            r.dest = path_of(new_path)?;
            Ok(())
        })
    }
}

unsafe extern "C" fn copy(
    isolate: *mut PuyIsolate,
    path: *const PuyStr,
    dest: *const PuyStr,
) -> *const PuyWait {
    // SAFETY: what the extension gives is as the ABI says
    unsafe {
        start(isolate, FileOp::Copy, |_, r| {
            r.path = path_of(path)?;
            r.dest = path_of(dest)?;
            Ok(())
        })
    }
}

unsafe extern "C" fn set_time(
    isolate: *mut PuyIsolate,
    path: *const PuyStr,
    time: u32,
    nanos: i64,
) -> *const PuyWait {
    // SAFETY: what the extension gives is as the ABI says
    unsafe {
        start(isolate, FileOp::SetTime, |_, r| {
            r.path = path_of(path)?;
            r.number = one_of(time, PUY_TIME_MODIFIED, "time")?;
            r.second = nanos;
            Ok(())
        })
    }
}

unsafe extern "C" fn set_read_only(
    isolate: *mut PuyIsolate,
    path: *const PuyStr,
    read_only: u32,
) -> *const PuyWait {
    // SAFETY: what the extension gives is as the ABI says
    unsafe {
        start(isolate, FileOp::SetReadOnly, |_, r| {
            r.path = path_of(path)?;
            r.number = one_of(read_only, 1, "flag")?;
            Ok(())
        })
    }
}

unsafe extern "C" fn canonicalize(isolate: *mut PuyIsolate, path: *const PuyStr) -> *const PuyWait {
    // SAFETY: what the extension gives is as the ABI says
    unsafe {
        start(isolate, FileOp::Canonicalize, |_, r| {
            r.path = path_of(path)?;
            Ok(())
        })
    }
}
