//! The names of temporary files. Files that another `puy` may read at the same time are written
//! under a name of their own and renamed (`docs/spec/packages.md` 6.4), and the entries of the
//! cache are renamed before they are removed (6.9). What sets these names apart is the number of
//! the process.

/// The number that sets the temporary files of this process apart from those of the others: the
/// process id, or on WASI, where a process has none (`std::process::id` panics), a random number.
/// It stays the same while the process runs.
pub fn process_number() -> u64 {
    #[cfg(not(target_os = "wasi"))]
    return std::process::id().into();
    #[cfg(target_os = "wasi")]
    {
        static NUMBER: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
        *NUMBER.get_or_init(random_number)
    }
}

/// A random number. `wasi:random` does not fail, but `OsRandom` can say it did: then the time in
/// nanoseconds.
#[cfg(target_os = "wasi")]
fn random_number() -> u64 {
    use puy_host::Random;
    let mut bytes = [0; 8];
    match crate::runtime::OsRandom.fill(&mut bytes) {
        Ok(()) => u64::from_le_bytes(bytes),
        // The low digits, which differ between two starts, are kept
        Err(_) => std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64),
    }
}
