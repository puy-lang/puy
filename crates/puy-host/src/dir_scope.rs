//! A directory held open, under which every name stays (`docs/design/directory-scope.md`;
//! `docs/spec/stdlib/System.SysUtils/DirectoryScope.md`): what [`crate::Fs::open_scope`] opens.
//!
//! - A name is relative to the directory, with `/` between its parts (`\` too on Windows). `.` is
//!   the directory itself; empty parts are skipped, so a `/` at the end means nothing.
//! - `..` goes back to the parent of the directory reached so far, links included, and never above
//!   the directory held open.
//! - A name that leads out is an error of the kind [`crate::HostErrorKind::PathEscapes`], for
//!   which nothing outside was touched (`create_dir` with `recursive` may have created directories
//!   inside on the way). Its message names the part that led out ([`leads_out`], …) and never what
//!   a link points to.
//! - Checking a name and the operation on it are one: another program that replaces a directory
//!   with a link meanwhile cannot make the operation leave the directory.

use crate::fs::{no_hard_links, no_owner, no_permissions};
use crate::{
    DirReader, File, FileTimes, HostError, HostErrorKind, HostFuture, Metadata, OpenOptions,
    OwnedOsHandle, no_creation_permissions, ready,
};

/// The symbolic links that a name in a [`DirScope`] may go through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ScopeLinks {
    /// The relative ones that lead to a place under the directory.
    #[default]
    InsideOnly,
    /// None.
    NoLinks,
    /// All, wherever they lead. A name may then have no `..`, and nothing keeps other programs
    /// from replacing directories with links.
    FollowOutside,
}

/// The most symbolic links one name goes through, as many as Linux follows.
pub const MAX_SCOPE_LINKS: usize = 40;

fn escapes(message: String) -> HostError {
    HostError::new(HostErrorKind::PathEscapes, message)
}

/// The error of `part`, the beginning of a name, that leads out of the directory.
pub fn leads_out(part: &str) -> HostError {
    escapes(format!("'{part}' leads out of the directory"))
}

/// The error of `part`, the beginning of a name, that is a link where none may be.
pub fn is_a_link(part: &str) -> HostError {
    escapes(format!("'{part}' is a symbolic link"))
}

/// The error of the absolute path `name`.
pub fn is_absolute(name: &str) -> HostError {
    escapes(format!("'{name}' is an absolute path"))
}

/// The error of a name with `..` under [`ScopeLinks::FollowOutside`].
pub fn has_dot_dot() -> HostError {
    escapes("the name contains '..'".to_string())
}

fn unsupported<T: 'static>() -> HostFuture<T> {
    ready(Err(HostError::unsupported(
        "the directory gives no handle on this system",
    )))
}

/// A directory held open. The operations are those of [`crate::Fs`] with names in the directory;
/// where they take `follow_links`, it is about the last part of the name, and the others follow
/// the last part unless they say otherwise. Dropping it closes the directory; what was opened with
/// it stays open.
pub trait DirScope {
    /// Whether no program can lead an operation out by replacing directories with links meanwhile.
    fn is_race_free(&self) -> bool;
    /// Opens a file. `create_new` does not follow the last part.
    fn open(&mut self, name: &str, options: OpenOptions) -> HostFuture<Box<dyn File>>;
    /// Holds the directory `name` open, with the same rule for links.
    fn open_scope(&mut self, name: &str) -> HostFuture<Box<dyn DirScope>>;
    fn metadata(&mut self, name: &str, follow_links: bool) -> HostFuture<Metadata>;
    fn read_dir(&mut self, name: &str) -> HostFuture<Box<dyn DirReader>>;
    fn create_dir(&mut self, name: &str, recursive: bool) -> HostFuture<()>;
    /// `Unsupported` where files have no permission bits, and by default.
    fn create_dir_with_permissions(&mut self, name: &str, permissions: u32) -> HostFuture<()> {
        let _ = (name, permissions);
        ready(Err(no_creation_permissions()))
    }
    /// Removes an empty directory (not a link to one).
    fn remove_dir(&mut self, name: &str) -> HostFuture<()>;
    /// Removes a file or a link itself.
    fn remove_file(&mut self, name: &str) -> HostFuture<()>;
    /// Renames or moves what is at `from` (a link itself), replacing `to` where the OS does so.
    fn rename(&mut self, from: &str, to: &str) -> HostFuture<()>;
    fn set_times(&mut self, name: &str, times: FileTimes) -> HostFuture<()>;
    /// `Unsupported` where files have no permission bits, and by default.
    fn set_permissions(&mut self, name: &str, permissions: u32) -> HostFuture<()> {
        let _ = (name, permissions);
        ready(Err(no_permissions()))
    }
    /// `Unsupported` where files have no numeric owner, and by default.
    fn set_owner(
        &mut self,
        name: &str,
        user: Option<u32>,
        group: Option<u32>,
        follow_links: bool,
    ) -> HostFuture<()> {
        let _ = (name, user, group, follow_links);
        ready(Err(no_owner()))
    }
    /// Creates the link `name`. `target` is not checked: a link that leads out can be created,
    /// but not gone through.
    fn create_symlink(&mut self, name: &str, target: &str) -> HostFuture<()>;
    /// Creates `name` as another name of the file `target`, a name in the directory too. A link
    /// at `target` is not followed, so that nothing outside gets a name inside. `Unsupported` as
    /// of [`crate::Fs::create_hard_link`].
    fn create_hard_link(&mut self, name: &str, target: &str) -> HostFuture<()> {
        let _ = (name, target);
        ready(Err(no_hard_links()))
    }
    fn read_link(&mut self, name: &str) -> HostFuture<String>;
    /// Starts to delete the entry `name` with everything in it
    /// (`docs/design/directory-scope.md` 5); the [`TreeDeletion`] does the work. No link is
    /// followed there, and [`ScopeLinks::FollowOutside`] counts as `InsideOnly` on the way. What
    /// is mounted below stays with the directories above it, and with `cross_mounts` its contents
    /// go, but not the directory it is mounted on. `Unsupported`, before anything is deleted,
    /// where the OS has mounts and does not tell them here, and by default.
    fn delete_tree(&mut self, name: &str, cross_mounts: bool) -> HostFuture<Box<dyn TreeDeletion>> {
        let _ = (name, cross_mounts);
        ready(Err(HostError::unsupported(
            "deleting a tree is not supported on this system",
        )))
    }
    /// A handle of the file or directory `name` for the calls of the OS that take one (a mount;
    /// `docs/design/directory-scope.md` 9.1). It may allow nothing else (`O_PATH` of Linux).
    fn os_target(&mut self, name: &str) -> HostFuture<OwnedOsHandle> {
        let _ = name;
        unsupported()
    }
    /// A handle as of [`DirScope::os_target`] of the directory that holds `name`, and the one name
    /// in it, which is not opened and may be a link.
    fn os_parent(&mut self, name: &str) -> HostFuture<(OwnedOsHandle, String)> {
        let _ = name;
        unsupported()
    }
}

/// A tree being deleted ([`DirScope::delete_tree`]). Dropped before its end, it leaves the rest.
pub trait TreeDeletion {
    /// Goes on for about `max` entries, and tells whether that was the end. What cannot be deleted
    /// does not stop the rest: the first such failure is the result of the last step, its message
    /// the text to show after the name of the tree.
    fn step(&mut self, max: usize) -> HostFuture<bool>;
}
