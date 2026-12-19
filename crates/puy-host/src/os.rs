//! Information about the OS and the process (`docs/design/stdlib.md` 3.4.1, 3.10).
//!
//! The methods are synchronous. A value the target cannot give is not an error: it is the
//! empty string or the fixed value each method documents (requirements §5.8, Q62).

use crate::HostError;

/// The language tags of [`Os::preferred_languages`] as it returns them: in the order given,
/// without empty tags and without a tag equal to an earlier one ignoring ASCII case (the first
/// spelling stays).
pub fn distinct_language_tags(mut tags: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    tags.retain(|tag| !tag.is_empty() && seen.insert(tag.to_ascii_lowercase()));
    tags
}

/// The name and the version of the OS (`TOSVersion`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct OsVersion {
    /// The kind of OS, in the spelling of Rust's `std::env::consts::OS` (`linux`, `macos`,
    /// `windows`, `wasi`, …), or `browser`.
    pub platform: String,
    /// The CPU architecture, in the spelling of `std::env::consts::ARCH` (`x86_64`, `aarch64`,
    /// `wasm32`, …).
    pub arch: String,
    /// A name for people (`Windows`, `macOS`, the `PRETTY_NAME` of a Linux distribution, …).
    pub name: String,
    /// The version (on Linux, of the kernel). 0 where it cannot be read.
    pub major: u32,
    pub minor: u32,
    pub build: u32,
}

/// Information about the user the process runs as (`TUserInfo`).
#[derive(Debug, Default, Clone, PartialEq, Eq, Hash)]
pub struct UserInfo {
    /// The login name, or an empty string if unavailable.
    pub name: String,
    /// The POSIX user and primary group IDs, absent on other targets.
    pub user_id: Option<u32>,
    pub group_id: Option<u32>,
    /// The home directory, or an empty string if unavailable.
    pub home_dir: String,
    /// The Windows user SID as text, empty on other targets or if unavailable.
    pub sid: String,
}

/// The OS and the process.
pub trait Os {
    /// The process ID (0 where there is none, as on WASI and in the browser).
    fn process_id(&mut self) -> Result<u32, HostError>;
    /// The number of logical processors the process may use (at least 1).
    fn cpu_count(&mut self) -> Result<u32, HostError>;
    /// The directory for temporary files (`''` where there is none).
    fn temp_dir(&mut self) -> Result<String, HostError>;
    /// The home directory of the user (`''` where there is none).
    fn home_dir(&mut self) -> Result<String, HostError>;
    /// Information about the process user (empty fields and absent IDs if unavailable).
    fn user_info(&mut self) -> Result<UserInfo, HostError>;
    /// The host name (`''` if unavailable).
    fn host_name(&mut self) -> Result<String, HostError>;
    /// The absolute path of the running executable (`''` if unavailable). With `resolve_links`
    /// the path has its symbolic links and `.` / `..` resolved; without it, it is the value the
    /// OS reports, which may or may not be resolved.
    fn executable_path(&mut self, resolve_links: bool) -> Result<String, HostError>;
    /// The program and the arguments that start the running program again in another process
    /// (the executable first; the caller appends the program's own arguments), or an empty list
    /// where it cannot be started again (a program read from standard input, a test, a target
    /// without processes).
    fn self_command(&mut self) -> Result<Vec<String>, HostError> {
        Ok(Vec::new())
    }
    /// The working directory. It is one per process: a change is seen by every isolate.
    fn current_dir(&mut self) -> Result<String, HostError>;
    /// Changes the working directory.
    fn set_current_dir(&mut self, path: &str) -> Result<(), HostError>;
    /// The name and the version of the OS.
    fn os_version(&mut self) -> Result<OsVersion, HostError>;
    /// The OS language tags in preference order, without empty or duplicate tags
    /// (compared ignoring ASCII case). If unavailable, returns an empty list.
    fn preferred_languages(&mut self) -> Result<Vec<String>, HostError> {
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Empty tags disappear and the first spelling survives an ASCII case-insensitive match.
    #[test]
    fn distinct_tags_keep_the_first_spelling() {
        let tags = ["", "ja-JP", "ja-jp", "en", ""].map(str::to_owned);
        assert_eq!(distinct_language_tags(tags.to_vec()), ["ja-JP", "en"]);
    }
}
