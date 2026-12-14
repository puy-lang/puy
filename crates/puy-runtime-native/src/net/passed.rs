//! Listening sockets a parent process passed to this one (`TCommand.PassListener`,
//! `docs/spec/stdlib/Puy.Net.Sockets/README.md` 5.7). The parent names their handle numbers in
//! [`PASSED_LISTENERS_VAR`]; this process claims them once, the first time a host is made or a
//! child is started, so that the children it starts do not inherit them, and hands them to the
//! first `TTcpListener.PassedListeners`.

use std::net::TcpListener;
use std::sync::{Mutex, MutexGuard, OnceLock};

use puy_host::{HostError, PASSED_LISTENERS_VAR};

use super::sys;

type Claimed = Option<Result<Vec<TcpListener>, HostError>>;

fn claimed() -> MutexGuard<'static, Claimed> {
    static CLAIMED: OnceLock<Mutex<Claimed>> = OnceLock::new();
    CLAIMED
        .get_or_init(|| Mutex::new(read()))
        .lock()
        .unwrap_or_else(|error| error.into_inner())
}

/// Claims the passed listeners, if it was not done yet: they no longer go to children.
pub(crate) fn claim() {
    drop(claimed());
}

/// The passed listeners, in the order the parent passed them; none after the first call.
pub(crate) fn take() -> Result<Vec<TcpListener>, HostError> {
    claimed().take().unwrap_or(Ok(Vec::new()))
}

/// Reads the variable and takes the handles it names; `None` without the variable.
fn read() -> Claimed {
    let value = std::env::var_os(PASSED_LISTENERS_VAR)?;
    Some(claim_from(&value.to_string_lossy()))
}

/// Takes the handles that the value of the variable names.
fn claim_from(value: &str) -> Result<Vec<TcpListener>, HostError> {
    parse(value).and_then(|numbers| {
        // Check all before taking any: a handle that is not a listener is not this process's.
        // The listeners that pass are taken even when another fails, and then closed: they
        // were passed to this process, and must not go on to its children.
        let mut refused = None;
        let mut listeners = Vec::new();
        for number in numbers {
            if !sys::is_listening_stream(number) {
                refused.get_or_insert(number);
                continue;
            }
            // SAFETY: the number is an open listening socket of an IP family, named once
            // (`parse`), that the parent passed for this process to own.
            listeners.push(unsafe { sys::own_passed_listener(number) });
        }
        let listeners = listeners
            .into_iter()
            .collect::<std::io::Result<Vec<_>>>()
            .map_err(|error| HostError::from_io(&error))?;
        match refused {
            Some(number) => Err(not_a_listener(number)),
            None => Ok(listeners),
        }
    })
}

/// The handle numbers of the variable: decimal, separated by commas, each once.
fn parse(value: &str) -> Result<Vec<u64>, HostError> {
    let mut numbers = Vec::new();
    if value.is_empty() {
        return Ok(numbers);
    }
    for part in value.split(',') {
        let number = part
            .parse::<u64>()
            .ok()
            .filter(|_| part.bytes().all(|b| b.is_ascii_digit()))
            .ok_or_else(|| {
                HostError::other(format!(
                    "{PASSED_LISTENERS_VAR} has an invalid handle number `{part}`"
                ))
            })?;
        if numbers.contains(&number) {
            return Err(HostError::other(format!(
                "{PASSED_LISTENERS_VAR} names the handle {number} twice"
            )));
        }
        numbers.push(number);
    }
    Ok(numbers)
}

fn not_a_listener(number: u64) -> HostError {
    HostError::other(format!("the handle {number} is not a listening TCP socket"))
}

/// Sets [`PASSED_LISTENERS_VAR`] in a child's environment to `numbers`, or removes it without
/// any: a child sees only the listeners passed to it.
pub(crate) fn set_var(env: &mut Vec<(String, String)>, numbers: &[u64]) {
    env.retain(|(name, _)| {
        if cfg!(windows) {
            !name.eq_ignore_ascii_case(PASSED_LISTENERS_VAR)
        } else {
            name != PASSED_LISTENERS_VAR
        }
    });
    if !numbers.is_empty() {
        let value = numbers
            .iter()
            .map(u64::to_string)
            .collect::<Vec<_>>()
            .join(",");
        env.push((PASSED_LISTENERS_VAR.to_owned(), value));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Handle numbers are plain decimal, each once; an empty value names none.
    #[test]
    fn parses_handle_numbers() {
        assert_eq!(parse("").unwrap(), Vec::<u64>::new());
        assert_eq!(parse("3").unwrap(), vec![3]);
        assert_eq!(parse("5,3,12").unwrap(), vec![5, 3, 12]);
        for bad in ["a", "3,", ",3", "+3", " 3", "3,3", "-1"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    // A Unix domain listener is refused before anything is taken from it, while the TCP
    // listener beside it is taken and closed rather than left to the children. Tests run in
    // parallel in one process and may reopen a closed descriptor number at once, so a number is
    // taken to hold a listener only while it is still bound to that listener's own address.
    #[cfg(unix)]
    #[test]
    fn refuses_a_unix_domain_listener_without_taking_it() {
        use std::os::fd::{FromRawFd, IntoRawFd, OwnedFd, RawFd};

        // The address the socket under the number is bound to, without taking the number;
        // `None` when the number is closed or not a socket.
        fn bound(fd: RawFd) -> Option<Vec<u8>> {
            // SAFETY: an all-zero `sockaddr_storage` is a valid value of the plain C struct.
            let mut addr: libc::sockaddr_storage = unsafe { std::mem::zeroed() };
            let mut len = std::mem::size_of_val(&addr) as libc::socklen_t;
            // SAFETY: getsockname only writes up to `len` bytes into `addr` and `len`; it
            // neither closes nor takes the number, whatever the number refers to.
            let ok = unsafe { libc::getsockname(fd, (&raw mut addr).cast(), &mut len) } == 0;
            // SAFETY: `addr` is initialized, and getsockname reports at most its size in `len`.
            let bytes =
                unsafe { std::slice::from_raw_parts((&raw const addr).cast::<u8>(), len as usize) };
            ok.then(|| bytes.to_vec())
        }

        let dir = std::env::temp_dir().join(format!("puy-passed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("listener.sock");
        let _ = std::fs::remove_file(&path);
        let unix = std::os::unix::net::UnixListener::bind(&path)
            .unwrap()
            .into_raw_fd();
        let tcp = TcpListener::bind("127.0.0.1:0").unwrap().into_raw_fd();
        let unix_addr = bound(unix).expect("the Unix domain listener is bound");
        let tcp_addr = bound(tcp).expect("the TCP listener is bound");

        let error = claim_from(&format!("{tcp},{unix}")).unwrap_err();
        assert_eq!(
            error.message,
            format!("the handle {unix} is not a listening TCP socket")
        );
        assert_eq!(
            bound(unix).as_ref(),
            Some(&unix_addr),
            "the Unix domain listener stays open"
        );
        assert_ne!(
            bound(tcp).as_ref(),
            Some(&tcp_addr),
            "the TCP listener is closed"
        );

        // SAFETY: the test owns the descriptor, which the claim left alone.
        drop(unsafe { OwnedFd::from_raw_fd(unix) });
        let _ = std::fs::remove_dir_all(&dir);
    }

    // The variable is replaced by the child's own list, or removed.
    #[test]
    fn sets_the_variable_of_a_child() {
        let mut env = vec![
            ("A".to_owned(), "1".to_owned()),
            (PASSED_LISTENERS_VAR.to_owned(), "9".to_owned()),
        ];
        set_var(&mut env, &[4, 7]);
        assert_eq!(
            env,
            [
                ("A".to_owned(), "1".to_owned()),
                (PASSED_LISTENERS_VAR.to_owned(), "4,7".to_owned()),
            ]
        );
        set_var(&mut env, &[]);
        assert_eq!(env, [("A".to_owned(), "1".to_owned())]);
    }
}
