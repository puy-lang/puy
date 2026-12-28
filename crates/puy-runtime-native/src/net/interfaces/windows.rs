//! `GetAdaptersAddresses`.

use std::io;
use std::mem::size_of;
use std::ptr::null;

use puy_host::{InterfaceAddress, NetworkInterface};
use windows_sys::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_NO_DATA, ERROR_SUCCESS};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses,
    IF_TYPE_SOFTWARE_LOOPBACK, IP_ADAPTER_ADDRESSES_LH, IP_ADAPTER_UNICAST_ADDRESS_LH,
};
use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows_sys::Win32::Networking::WinSock::{AF_UNSPEC, SOCKADDR_STORAGE, SOCKET_ADDRESS};

use crate::net::sys;

/// Aligned as the structures in it need.
type Buffer = Vec<u64>;

/// The list of the OS, whose first adapter is at the start; `None` without adapters.
fn adapters() -> io::Result<Option<Buffer>> {
    // Large enough for most machines at once
    let mut size: u32 = 16 * 1024;
    // The list can grow between the call that tells its size and the next one.
    for _ in 0..8 {
        let mut buffer: Buffer = vec![0; (size as usize).div_ceil(size_of::<u64>())];
        // SAFETY: the buffer has at least `size` bytes, and `size` is a valid place.
        let result = unsafe {
            GetAdaptersAddresses(
                u32::from(AF_UNSPEC),
                GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER,
                null(),
                buffer.as_mut_ptr().cast(),
                &raw mut size,
            )
        };
        match result {
            ERROR_SUCCESS => return Ok(Some(buffer)),
            ERROR_NO_DATA => return Ok(None),
            ERROR_BUFFER_OVERFLOW => {}
            code => return Err(io::Error::from_raw_os_error(code.cast_signed())),
        }
    }
    Err(io::Error::from_raw_os_error(
        ERROR_BUFFER_OVERFLOW.cast_signed(),
    ))
}

pub(super) fn list() -> io::Result<Vec<NetworkInterface>> {
    let Some(buffer) = adapters()? else {
        return Ok(Vec::new());
    };
    let mut interfaces = Vec::new();
    let mut next = buffer.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
    // SAFETY: the links of the list are null or point into the buffer, which outlives the loop.
    while let Some(adapter) = unsafe { next.as_ref() } {
        interfaces.push(NetworkInterface {
            // SAFETY: the name is a NUL-terminated string in the buffer.
            name: unsafe { text(adapter.FriendlyName) },
            index: index(adapter),
            // SAFETY: the list is in the buffer.
            addresses: unsafe { addresses(adapter.FirstUnicastAddress) },
            is_up: adapter.OperStatus == IfOperStatusUp,
            is_loopback: adapter.IfType == IF_TYPE_SOFTWARE_LOOPBACK,
        });
        next = adapter.Next;
    }
    Ok(interfaces)
}

/// The index for IPv4, or the one for IPv6 where IPv4 is off.
fn index(adapter: &IP_ADAPTER_ADDRESSES_LH) -> u32 {
    // SAFETY: every bit pattern of the union is valid.
    match unsafe { adapter.Anonymous1.Anonymous.IfIndex } {
        0 => adapter.Ipv6IfIndex,
        index => index,
    }
}

/// # Safety
///
/// `from` points to a NUL-terminated string.
unsafe fn text(from: *const u16) -> String {
    // SAFETY: the caller's promise: every unit up to the NUL is readable.
    let units: Vec<u16> = (0..)
        .map(|i| unsafe { from.add(i).read() })
        .take_while(|&unit| unit != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

/// # Safety
///
/// `next` is null or the first of a valid list.
unsafe fn addresses(mut next: *const IP_ADAPTER_UNICAST_ADDRESS_LH) -> Vec<InterfaceAddress> {
    let mut addresses = Vec::new();
    // SAFETY: the caller's promise.
    while let Some(unicast) = unsafe { next.as_ref() } {
        // SAFETY: the address belongs to the valid entry.
        if let Some(storage) = unsafe { storage(&unicast.Address) }
            && let Ok(address) = sys::decode_address(&storage)
        {
            addresses.push(InterfaceAddress {
                ip: address.ip(),
                prefix_length: unicast.OnLinkPrefixLength,
            });
        }
        next = unicast.Next;
    }
    addresses
}

/// A copy with the size and alignment of the storage for any family.
///
/// # Safety
///
/// The pointer of `address` is null or has as many bytes as `address` says.
unsafe fn storage(address: &SOCKET_ADDRESS) -> Option<SOCKADDR_STORAGE> {
    let length = usize::try_from(address.iSockaddrLength).ok()?;
    if address.lpSockaddr.is_null() || length > size_of::<SOCKADDR_STORAGE>() {
        return None;
    }
    let mut storage = SOCKADDR_STORAGE::default();
    // SAFETY: the source has `length` bytes, which fit in the storage.
    unsafe {
        address
            .lpSockaddr
            .cast::<u8>()
            .copy_to_nonoverlapping((&raw mut storage).cast(), length);
    }
    Some(storage)
}
