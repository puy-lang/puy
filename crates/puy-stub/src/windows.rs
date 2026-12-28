//! Starting the runtime on Windows: unpacked once into the cache and run as a child process with
//! the command line of this one ([`puy_unpack::child`]). The stub exits with its exit code.

use puy_host::payload::bundle;

use crate::{Attached, Failure};

/// Starts the runtime of `attached` and exits with its exit code; returns only when it cannot
/// start.
pub fn start(attached: Attached, exe: &str) -> Failure {
    let path = match attached.cached(&attached.runtime) {
        Ok(path) => path,
        Err(f) => return f,
    };
    // SAFETY: the stub runs on one thread, so nothing reads the environment meanwhile.
    unsafe { std::env::set_var(bundle::PAYLOAD_FROM, bundle::payload_from(&[], exe)) };
    match puy_unpack::child::run(&path, false) {
        Ok(code) => std::process::exit(code as i32),
        Err(e) => attached.cannot_run(&path, &e),
    }
}
