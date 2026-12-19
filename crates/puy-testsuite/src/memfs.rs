//! A file system in memory and a fixed OS for the cases (`// puy-test: test-fs`;
//! `docs/design/testing.md` 3.2): the same results on every platform, and nothing touches the
//! disk.
//!
//! The file system is `puy-host`'s [`MemoryFs`] (paths use `/` only; a relative path is
//! joined to the working directory, which `Os` changes) with a clock that stands still at
//! [`MEM_TIME`], so every path has that time until `set_times` sets it. The tree starts with the
//! working directory `/work` and the directories `/tmp` and `/home/puy`.

use puy_host::{Fs, HostError, HostErrorKind, MemoryFs, Os, OsVersion, UserInfo};

/// The time of the clock of the memory file system: 2026-01-02T03:04:05Z, in nanoseconds since
/// the UNIX epoch.
pub const MEM_TIME: i64 = 1_767_323_045_000_000_000;

/// The shared state of the file system and its [`FixedOs`].
#[derive(Clone)]
pub struct MemHost(MemoryFs);

impl MemHost {
    pub fn new() -> MemHost {
        let fs = MemoryFs::with_clock(|| MEM_TIME);
        for d in ["/work", "/tmp", "/home/puy"] {
            fs.create_dir_all(d).expect("a new tree");
        }
        fs.set_current_dir("/work").expect("created above");
        MemHost(fs)
    }

    /// The file system.
    pub fn fs(&self) -> Box<dyn Fs> {
        Box::new(self.0.clone())
    }

    /// The OS, reporting `platform` (`linux`, `windows`, …) as its kind.
    pub fn os(&self, platform: &str) -> Box<dyn Os> {
        Box::new(FixedOs {
            host: self.clone(),
            platform: platform.to_string(),
        })
    }
}

impl Default for MemHost {
    fn default() -> Self {
        Self::new()
    }
}

struct FixedOs {
    host: MemHost,
    platform: String,
}

impl Os for FixedOs {
    fn process_id(&mut self) -> Result<u32, HostError> {
        Ok(4242)
    }

    fn cpu_count(&mut self) -> Result<u32, HostError> {
        Ok(4)
    }

    fn temp_dir(&mut self) -> Result<String, HostError> {
        Ok("/tmp".into())
    }

    fn home_dir(&mut self) -> Result<String, HostError> {
        Ok("/home/puy".into())
    }

    fn user_info(&mut self) -> Result<UserInfo, HostError> {
        Ok(UserInfo {
            name: "puy".into(),
            user_id: Some(1000),
            group_id: Some(1000),
            home_dir: self.home_dir()?,
            sid: String::new(),
        })
    }

    fn host_name(&mut self) -> Result<String, HostError> {
        Ok("puy-host".into())
    }

    /// A link to the real file, so the cases can tell whether `resolve_links` reached the host.
    fn executable_path(&mut self, resolve_links: bool) -> Result<String, HostError> {
        Ok(if resolve_links {
            "/opt/puy/bin/puy"
        } else {
            "/usr/local/bin/puy"
        }
        .into())
    }

    /// Fails, as on Unix, once the working directory has been removed.
    fn current_dir(&mut self) -> Result<String, HostError> {
        let cwd = self.host.0.current_dir();
        if self.host.0.is_dir(&cwd) {
            Ok(cwd)
        } else {
            Err(
                HostError::new(HostErrorKind::NotFound, "no such file or directory")
                    .with_os_code(Some(2)),
            )
        }
    }

    fn set_current_dir(&mut self, path: &str) -> Result<(), HostError> {
        self.host.0.set_current_dir(path)
    }

    fn os_version(&mut self) -> Result<OsVersion, HostError> {
        Ok(OsVersion {
            platform: self.platform.clone(),
            arch: "x86_64".into(),
            name: "Puy Test OS".into(),
            major: 1,
            minor: 2,
            build: 3,
        })
    }
}
