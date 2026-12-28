use super::*;

use std::ffi::{OsStr, c_void};
use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};

/// `STATUS_CONTROL_C_EXIT`, as the exit code of a child.
pub const CTRL_C_CODE: i64 = 0xC000_013A_u32 as i32 as i64;

/// The directory and the parameters of the program, for [`helper`].
const HELPER_DIR: &str = "PUY_TEST_CONSOLE_DIR";
const HELPER_ARGS: &str = "PUY_TEST_CONSOLE_ARGS";

type Handle = *mut c_void;

#[repr(C)]
struct StartupInfoEx {
    size: u32,
    reserved: *mut u16,
    desktop: *mut u16,
    title: *mut u16,
    place: [u32; 7],
    flags: u32,
    show_window: u16,
    reserved_size: u16,
    reserved_bytes: *mut u8,
    std_handles: [Handle; 3],
    attributes: *mut c_void,
}

#[repr(C)]
struct ProcessInformation {
    process: Handle,
    thread: Handle,
    process_id: u32,
    thread_id: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Coord {
    x: i16,
    y: i16,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreatePipe(read: *mut Handle, write: *mut Handle, security: *const c_void, size: u32)
    -> i32;
    fn CreatePseudoConsole(
        size: Coord,
        input: Handle,
        output: Handle,
        flags: u32,
        console: *mut Handle,
    ) -> i32;
    fn ClosePseudoConsole(console: Handle);
    fn InitializeProcThreadAttributeList(
        list: *mut c_void,
        count: u32,
        flags: u32,
        size: *mut usize,
    ) -> i32;
    fn UpdateProcThreadAttribute(
        list: *mut c_void,
        flags: u32,
        attribute: usize,
        value: *const c_void,
        size: usize,
        previous: *mut c_void,
        returned: *mut usize,
    ) -> i32;
    fn DeleteProcThreadAttributeList(list: *mut c_void);
    fn CreateProcessW(
        application: *const u16,
        command_line: *mut u16,
        process_security: *const c_void,
        thread_security: *const c_void,
        inherit: i32,
        flags: u32,
        environment: *const c_void,
        directory: *const u16,
        startup: *const StartupInfoEx,
        information: *mut ProcessInformation,
    ) -> i32;
    fn GetConsoleMode(handle: Handle, mode: *mut u32) -> i32;
    fn SetConsoleCtrlHandler(
        handler: Option<unsafe extern "system" fn(u32) -> i32>,
        add: i32,
    ) -> i32;
}

/// The settings to compare, as [`helper`] wrote them.
pub fn settings(written: &str) -> String {
    written.into()
}

fn check(result: i32) {
    assert_ne!(result, 0, "{}", io::Error::last_os_error());
}

fn pipe() -> (OwnedHandle, OwnedHandle) {
    let (mut read, mut write) = (null_mut(), null_mut());
    // SAFETY: the call opens both ends, which are owned from here on.
    unsafe {
        check(CreatePipe(&mut read, &mut write, null(), 0));
        (
            OwnedHandle::from_raw_handle(read),
            OwnedHandle::from_raw_handle(write),
        )
    }
}

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

/// A pseudo-console. This test program runs in it again, as [`helper`].
pub struct Terminal {
    console: Handle,
}

impl Terminal {
    pub fn start(dir: &Path, args: &[&str]) -> (Terminal, Box<dyn Read + Send>, Box<dyn Write>) {
        let (console_input, input) = pipe();
        let (output, console_output) = pipe();
        let mut console = null_mut();
        let size = Coord {
            x: COLUMNS as i16,
            y: ROWS as i16,
        };
        // SAFETY: the pipes are open; the console keeps ends of its own.
        let result = unsafe {
            CreatePseudoConsole(
                size,
                console_input.as_raw_handle(),
                console_output.as_raw_handle(),
                0,
                &mut console,
            )
        };
        assert_eq!(result, 0, "CreatePseudoConsole: {result:#x}");
        let terminal = Terminal { console };
        terminal.start_helper(dir, args);
        (
            terminal,
            Box::new(File::from(output)),
            Box::new(File::from(input)),
        )
    }

    /// `std::process::Command` cannot start a program in a pseudo-console.
    fn start_helper(&self, dir: &Path, args: &[&str]) {
        const PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE: usize = 0x0002_0016;
        const EXTENDED_STARTUPINFO_PRESENT: u32 = 0x0008_0000;
        const CREATE_UNICODE_ENVIRONMENT: u32 = 0x0000_0400;
        const STARTF_USESTDHANDLES: u32 = 0x0000_0100;

        let program = std::env::current_exe().expect("the test program");
        let program = wide(program.as_os_str());
        let mut command_line = wide(OsStr::new(
            "console platform::helper --exact --nocapture --test-threads=1",
        ));
        let mut environment = Vec::new();
        let own = [
            (HELPER_DIR.into(), dir.as_os_str().to_owned()),
            (HELPER_ARGS.into(), args.join(" ").into()),
        ];
        for (name, value) in std::env::vars_os().chain(own) {
            environment.extend(name.encode_wide());
            environment.push(u16::from(b'='));
            environment.extend(wide(&value));
        }
        environment.push(0);

        // SAFETY: the first call only gives the size of the list, which the second initializes in
        // a buffer of that size, aligned as pointers; everything passed lives until the end.
        unsafe {
            let mut size = 0;
            InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut size);
            let mut buffer = vec![0usize; size.div_ceil(size_of::<usize>())];
            let list = buffer.as_mut_ptr().cast();
            check(InitializeProcThreadAttributeList(list, 1, 0, &mut size));
            check(UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE,
                self.console,
                size_of::<Handle>(),
                null_mut(),
                null_mut(),
            ));
            let mut startup = std::mem::zeroed::<StartupInfoEx>();
            startup.size = size_of::<StartupInfoEx>() as u32;
            // Without handles, so that it gets the console's, not the redirected ones of the tests
            startup.flags = STARTF_USESTDHANDLES;
            startup.attributes = list;
            let mut started = std::mem::zeroed::<ProcessInformation>();
            check(CreateProcessW(
                program.as_ptr(),
                command_line.as_mut_ptr(),
                null(),
                null(),
                0,
                EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
                environment.as_ptr().cast(),
                null(),
                &startup,
                &mut started,
            ));
            DeleteProcThreadAttributeList(list);
            drop(OwnedHandle::from_raw_handle(started.process));
            drop(OwnedHandle::from_raw_handle(started.thread));
        }
    }

    /// Ends the programs still in the console, and the output.
    pub fn close(&mut self) {
        let console = std::mem::replace(&mut self.console, null_mut());
        if !console.is_null() {
            // SAFETY: closed once.
            unsafe { ClosePseudoConsole(console) };
        }
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        self.close();
    }
}

unsafe extern "system" fn ignore(_event: u32) -> i32 {
    1
}

fn console_mode() -> String {
    let mut mode = 0;
    // SAFETY: the call writes the mode.
    check(unsafe { GetConsoleMode(io::stdin().as_raw_handle(), &mut mode) });
    format!("{mode:#x}")
}

// Not a test by itself: in the pseudo-console, runs the program between two looks at the settings
// of the console.
#[test]
fn helper() {
    let Some(dir) = std::env::var_os(HELPER_DIR) else {
        return;
    };
    let dir = PathBuf::from(dir);
    let args = std::env::var(HELPER_ARGS).expect("set with the directory");
    // Ctrl+C reaches every program of the console: this one goes on, and the program does not
    // inherit that it is ignored
    // SAFETY: plain calls.
    unsafe {
        SetConsoleCtrlHandler(None, 0);
        check(SetConsoleCtrlHandler(Some(ignore), 1));
    }
    fs::write(dir.join("before"), console_mode()).expect("write the settings");
    let status = Command::new(env!("CARGO_BIN_EXE_puy"))
        .args(["run", "--color", "never", "app.pas"])
        .args(args.split_whitespace())
        .current_dir(&dir)
        .env("PUY_HOME", dir.join("puy-home"))
        .env("PUY_SHUTDOWN_GRACE", "300")
        .envs(crate::toolchain_of(&dir))
        .status()
        .expect("start puy");
    let code = status.code().expect("an exit code");
    fs::write(dir.join("code"), code.to_string()).expect("write the exit code");
    fs::write(dir.join("after"), console_mode()).expect("write the settings");
    fs::write(dir.join("done"), "").expect("write the end");
}
