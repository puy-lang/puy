//! A runtime embedded where SIGPIPE has its default action ignores it once a reactor exists
//! (`docs/design/process.md` 6.5). Its own test binary: it changes the process's disposition.

#![cfg(unix)]

fn sigpipe() -> usize {
    // SAFETY: only reads the disposition into a zeroed record.
    unsafe {
        let mut action = std::mem::zeroed::<libc::sigaction>();
        assert_eq!(
            libc::sigaction(libc::SIGPIPE, std::ptr::null(), &mut action),
            0
        );
        action.sa_sigaction
    }
}

// Like a C program, start with the default action; creating a reactor switches it to ignore.
#[test]
fn reactor_ignores_default_sigpipe() {
    // SAFETY: sets the default action, as a C program starts with.
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
    assert_eq!(sigpipe(), libc::SIG_DFL);
    let _reactor = puy_runtime_native::Reactor::new().unwrap();
    assert_eq!(sigpipe(), libc::SIG_IGN);
}
