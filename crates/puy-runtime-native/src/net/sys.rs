//! The OS layer of sockets: what std and mio do not offer (listener backlogs, dual-stack
//! binding, options, multicast by interface index).

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub(super) use unix::*;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(super) use windows::*;

/// A hop limit read from the OS. BSDs read -1 until it is set, meaning the kernel default (64
/// for unicast, 1 for multicast as in RFC 3493).
fn hops_or_default(value: i32, multicast: bool) -> u32 {
    match u32::try_from(value) {
        Ok(hops) => hops,
        Err(_) if multicast => 1,
        Err(_) => 64,
    }
}
