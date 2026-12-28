//! `getifaddrs`: one entry for each address of an interface, and one for its link layer.

use std::collections::HashMap;
use std::ffi::CStr;
use std::io;
use std::mem::offset_of;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use puy_host::{InterfaceAddress, NetworkInterface};

use crate::net::sys;

/// The list of the OS, freed when dropped.
struct Entries(*mut libc::ifaddrs);

impl Entries {
    fn new() -> io::Result<Self> {
        let mut first = std::ptr::null_mut();
        // SAFETY: `first` is a valid place for the list.
        sys::check(unsafe { libc::getifaddrs(&raw mut first) })?;
        Ok(Self(first))
    }

    fn iter(&self) -> impl Iterator<Item = &libc::ifaddrs> {
        // SAFETY: the links of the list are null or valid until `self` is dropped.
        std::iter::successors(unsafe { self.0.as_ref() }, |entry| unsafe {
            entry.ifa_next.as_ref()
        })
    }
}

impl Drop for Entries {
    fn drop(&mut self) {
        // SAFETY: the list came from getifaddrs and is freed once.
        unsafe { libc::freeifaddrs(self.0) };
    }
}

pub(super) fn list() -> io::Result<Vec<NetworkInterface>> {
    let entries = Entries::new()?;
    let mut interfaces: Vec<NetworkInterface> = Vec::new();
    // Where the interface of a name is in `interfaces`; `None` when it has gone since
    let mut places: HashMap<&[u8], Option<usize>> = HashMap::new();
    for entry in entries.iter() {
        // SAFETY: every entry has a NUL-terminated name, valid as long as `entries`.
        let name = unsafe { CStr::from_ptr(entry.ifa_name) };
        // SAFETY: the addresses of the entry are null or valid as long as `entries`.
        let address = unsafe { address(entry.ifa_addr, entry.ifa_netmask) };
        // The entries of the link layer come first, so a new name of an address is a label.
        let owner = address.and_then(|_| owner(name.to_bytes(), places.keys().copied()));
        let place = *places
            .entry(owner.unwrap_or(name.to_bytes()))
            .or_insert_with(|| {
                // SAFETY: the name is NUL-terminated.
                let index = unsafe { libc::if_nametoindex(name.as_ptr()) };
                (index != 0).then(|| {
                    interfaces.push(NetworkInterface {
                        name: name.to_string_lossy().into_owned(),
                        index,
                        addresses: Vec::new(),
                        is_up: has_flags(entry, libc::IFF_UP | libc::IFF_RUNNING),
                        is_loopback: has_flags(entry, libc::IFF_LOOPBACK),
                    });
                    interfaces.len() - 1
                })
            });
        if let Some(place) = place {
            interfaces[place].addresses.extend(address);
        }
    }
    Ok(interfaces)
}

/// The interface of an address that the list calls `name`. Linux gives the label of the address
/// there, which starts with the name of the interface: `eth0:1`.
fn owner<'a>(name: &[u8], interfaces: impl Iterator<Item = &'a [u8]>) -> Option<&'a [u8]> {
    interfaces
        .filter(|interface| name.starts_with(interface))
        .max_by_key(|interface| interface.len())
}

fn has_flags(entry: &libc::ifaddrs, flags: libc::c_int) -> bool {
    let flags = flags.cast_unsigned();
    entry.ifa_flags & flags == flags
}

/// The IP address with the prefix of `mask`; `None` for other families (the link layer).
///
/// # Safety
///
/// Both are null or point to a socket address, complete for the family or as long as it says.
unsafe fn address(
    address: *const libc::sockaddr,
    mask: *const libc::sockaddr,
) -> Option<InterfaceAddress> {
    const V4: usize = offset_of!(libc::sockaddr_in, sin_addr);
    const V6: usize = offset_of!(libc::sockaddr_in6, sin6_addr);
    // SAFETY: the caller's promise.
    unsafe {
        let family = libc::c_int::from(address.as_ref()?.sa_family);
        Some(match family {
            libc::AF_INET => InterfaceAddress {
                ip: IpAddr::V4(Ipv4Addr::from(bytes::<4>(address, V4))),
                prefix_length: prefix_length(&mask_bytes::<4>(mask, V4)),
            },
            libc::AF_INET6 => InterfaceAddress {
                ip: IpAddr::V6(without_scope(Ipv6Addr::from(bytes::<16>(address, V6)))),
                prefix_length: prefix_length(&mask_bytes::<16>(mask, V6)),
            },
            _ => return None,
        })
    }
}

/// The bytes of a mask. An address without one is alone in its subnet.
///
/// # Safety
///
/// As for [`address`].
unsafe fn mask_bytes<const N: usize>(mask: *const libc::sockaddr, offset: usize) -> [u8; N] {
    if mask.is_null() {
        return [0xff; N];
    }
    // The family of a mask is not always set.
    // SAFETY: the caller's promise.
    unsafe { bytes(mask, offset) }
}

/// `N` bytes at `offset`. The BSDs cut the zeros at the end of a mask off and say so in `sa_len`.
///
/// # Safety
///
/// `from` points to a socket address that has the bytes, or is as long as it says.
unsafe fn bytes<const N: usize>(from: *const libc::sockaddr, offset: usize) -> [u8; N] {
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    // SAFETY: the caller's promise.
    let length = usize::from(unsafe { (*from).sa_len });
    #[cfg(any(target_os = "linux", target_os = "android"))]
    let length = offset + N;
    let from = from.cast::<u8>();
    std::array::from_fn(|i| {
        if offset + i < length {
            // SAFETY: within the length of the address.
            unsafe { from.add(offset + i).read() }
        } else {
            0
        }
    })
}

/// The number of ones at the start of a mask.
fn prefix_length(mask: &[u8]) -> u8 {
    let mut length = 0;
    for byte in mask {
        // At most 128 bits in all
        length += byte.leading_ones() as u8;
        if *byte != 0xff {
            break;
        }
    }
    length
}

/// The BSDs may keep the interface index in the second group of a link-local address, which is
/// zero by the standard (RFC 4291 2.5.6). Linux has the address as it was set.
fn without_scope(ip: Ipv6Addr) -> Ipv6Addr {
    let mut segments = ip.segments();
    if cfg!(not(any(target_os = "linux", target_os = "android"))) && ip.is_unicast_link_local() {
        segments[1] = 0;
    }
    Ipv6Addr::from(segments)
}

#[cfg(test)]
mod tests {
    use super::*;

    // A prefix ends within a byte as well as between two.
    #[test]
    fn prefix_length_counts_leading_ones() {
        for (mask, length) in [
            ([0, 0, 0, 0], 0),
            ([255, 0, 0, 0], 8),
            ([255, 255, 240, 0], 20),
            ([255, 255, 255, 255], 32),
        ] {
            assert_eq!(prefix_length(&mask), length, "{mask:?}");
        }
        assert_eq!(prefix_length(&[0xff; 16]), 128);
    }

    // An address without a mask (some point-to-point links) is alone in its subnet.
    #[test]
    fn missing_mask_is_a_full_prefix() {
        // SAFETY: null is allowed.
        let mask = unsafe { mask_bytes::<4>(std::ptr::null(), 4) };
        assert_eq!(prefix_length(&mask), 32);
    }

    // A label goes to the interface it starts with, the longest one, and an exact name to itself.
    #[test]
    fn label_belongs_to_the_longest_interface_name() {
        let interfaces: [&[u8]; 4] = [b"eth0", b"eth0.1", b"veth1", b"veth12"];
        for (name, expected) in [
            ("eth0:1", Some("eth0")),
            ("eth0vip", Some("eth0")),
            ("eth0.1:1", Some("eth0.1")),
            ("veth12", Some("veth12")),
            ("other", None),
        ] {
            assert_eq!(
                owner(name.as_bytes(), interfaces.into_iter()),
                expected.map(str::as_bytes),
                "{name}"
            );
        }
    }

    // The interface index some systems keep in a link-local address is not part of it.
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    #[test]
    fn link_local_address_has_no_scope() {
        for (from, to) in [
            ("fe80:4::1", "fe80::1"),
            ("fe80::1", "fe80::1"),
            ("2001:db8::1", "2001:db8::1"),
        ] {
            let from: Ipv6Addr = from.parse().expect("an address");
            assert_eq!(without_scope(from).to_string(), to, "{from}");
        }
    }
}
