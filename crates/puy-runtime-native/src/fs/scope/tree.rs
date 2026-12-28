//! The deletion of a tree in a directory held open (`docs/design/directory-scope.md` 5): the order
//! of the work, the same for every OS. What it does on one is a [`Place`].
//!
//! - Every entry is deleted from the open directory it is in, and a directory is entered only when
//!   it is one itself, so a link that takes its place is deleted and never followed.
//! - A directory is listed whole before anything in it is deleted: what a listing gives while
//!   entries go away differs between the systems.
//! - The directories on the way down are kept in a vector, and only the last [`KEPT_OPEN`] of them
//!   are open. One that was closed is opened again and must then be the same directory.
//! - What cannot be deleted is left with the directories above it, and the rest goes on.

use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use puy_host::{HostError, HostFuture, InlineHint, TreeDeletion};

use super::super::run;
use super::{KEPT_OPEN, RETRIES};

/// A directory held open, on one OS. An entry that is not there is an error of the kind
/// `NotFound`.
pub(super) trait Place: Sized + Send + 'static {
    /// The name of an entry as the OS has it, which may be no Unicode text.
    type Name: Clone + Send;
    /// Tells a directory from every other.
    type Id: PartialEq + Send;
    type Entries: Send;

    /// Opens the directory `name`, itself. `cross`: also when another file system is mounted
    /// there.
    fn enter(&self, name: &Self::Name, cross: bool) -> io::Result<Entered<Self>>;
    /// Deletes what is not a directory, a link itself.
    fn remove(&self, name: &Self::Name) -> io::Result<Removed>;
    /// Deletes an empty directory.
    fn remove_dir(&self, name: &Self::Name) -> io::Result<()>;
    /// Starts to list the directory.
    fn entries(&self) -> io::Result<Self::Entries>;
    /// The next entry, and whether it seemed to be a directory.
    fn next(entries: &mut Self::Entries) -> io::Result<Option<(Self::Name, bool)>>;
    /// `None` where the OS does not tell.
    fn id(&self) -> Option<Self::Id>;
    /// The directory it is in now, where the OS opens that at once.
    fn parent(&self) -> Option<Self>;
    /// The name for a message.
    fn text(name: &Self::Name) -> String;
    fn error(e: &io::Error) -> HostError;
}

pub(super) enum Entered<P> {
    Dir {
        dir: P,
        /// Whether another file system is mounted there.
        is_mount: bool,
    },
    /// A mount that is not to be entered.
    Mount,
    /// Something else than a directory.
    NotDir,
}

pub(super) enum Removed {
    Done,
    /// It is a directory, or a mount.
    IsDir,
    /// Another file is mounted on it.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    IsMount,
}

/// A directory whose entries are being deleted.
struct Level<P: Place> {
    name: P::Name,
    /// `None` while it is closed.
    dir: Option<P>,
    /// Taken when it is closed.
    id: Option<P::Id>,
    is_mount: bool,
    /// Until the end of the listing.
    listing: Option<P::Entries>,
    /// Those still to be deleted, and whether each seemed to be a directory.
    entries: Vec<(P::Name, bool)>,
    /// Whether something in it stays.
    keeps: bool,
    /// How often it was found not empty after everything in it was deleted.
    refilled: usize,
}

/// Why an entry stays.
enum Reason {
    Os(io::Error),
    Mount,
    /// Another program put something else there, or keeps doing so.
    Changing,
}

pub(super) struct Deletion<P: Place> {
    /// The directory that the tree is in.
    base: P,
    name: P::Name,
    /// The name of the tree as given.
    shown: String,
    cross: bool,
    is_started: bool,
    /// From the tree itself down.
    levels: Vec<Level<P>>,
    failure: Option<HostError>,
}

impl<P: Place> Deletion<P> {
    pub(super) fn new(base: P, name: P::Name, shown: String, cross: bool) -> Deletion<P> {
        Deletion {
            base,
            name,
            shown,
            cross,
            is_started: false,
            levels: Vec::new(),
            failure: None,
        }
    }

    /// Goes on for `max` entries; whether that was the end.
    fn step(&mut self, max: usize) -> Result<bool, HostError> {
        for _ in 0..max {
            if !self.advance() {
                return self.failure.take().map_or(Ok(true), Err);
            }
        }
        Ok(false)
    }

    /// Does one thing; `false` when there is nothing left to do.
    fn advance(&mut self) -> bool {
        let Some(level) = self.levels.last_mut() else {
            if self.is_started {
                return false;
            }
            self.is_started = true;
            self.delete(self.name.clone(), true, 0);
            return true;
        };
        if let Some(listing) = &mut level.listing {
            match P::next(listing) {
                Ok(Some(entry)) => level.entries.push(entry),
                Ok(None) => level.listing = None,
                Err(e) => {
                    level.listing = None;
                    self.keep_level(Reason::Os(e));
                }
            }
        } else if let Some((name, is_dir)) = level.entries.pop() {
            self.delete(name, is_dir, 0);
        } else {
            self.leave();
        }
        true
    }

    /// Deletes the entry `name` of the last level (or the tree itself), or goes into it.
    fn delete(&mut self, name: P::Name, mut is_dir: bool, refilled: usize) {
        if let Err(reason) = self.reopen() {
            return self.give_up_level(reason);
        }
        // Everything but the tree itself may be gone by now
        let may_miss = !self.levels.is_empty() || refilled > 0;
        let missing = |e: &io::Error| may_miss && e.kind() == io::ErrorKind::NotFound;
        for _ in 0..RETRIES {
            let parent = self.last_dir();
            if !is_dir {
                match parent.remove(&name) {
                    Ok(Removed::Done) => return,
                    Ok(Removed::IsDir) => is_dir = true,
                    Ok(Removed::IsMount) => return self.keep(&name, Reason::Mount),
                    Err(e) if missing(&e) => return,
                    Err(e) => return self.keep(&name, Reason::Os(e)),
                }
                continue;
            }
            let e = match parent.enter(&name, self.cross) {
                Ok(Entered::Dir { dir, is_mount }) => match dir.entries() {
                    Ok(listing) => {
                        self.levels.push(Level {
                            name,
                            dir: Some(dir),
                            id: None,
                            is_mount,
                            listing: Some(listing),
                            entries: Vec::new(),
                            keeps: false,
                            refilled,
                        });
                        return self.close_far();
                    }
                    Err(e) => e,
                },
                Ok(Entered::Mount) => return self.keep(&name, Reason::Mount),
                Ok(Entered::NotDir) => {
                    is_dir = false;
                    continue;
                }
                Err(e) => e,
            };
            if missing(&e) {
                return;
            }
            // Without the right to list it, it can still be deleted if it is empty
            if e.kind() == io::ErrorKind::PermissionDenied {
                match parent.remove_dir(&name) {
                    Ok(()) => return,
                    Err(e) if missing(&e) => return,
                    Err(_) => {}
                }
            }
            return self.keep(&name, Reason::Os(e));
        }
        self.keep(&name, Reason::Changing);
    }

    /// Closes the directory that is [`KEPT_OPEN`] above the last one.
    fn close_far(&mut self) {
        let Some(far) = self.levels.len().checked_sub(KEPT_OPEN + 1) else {
            return;
        };
        let level = &mut self.levels[far];
        if let Some(dir) = level.dir.take() {
            level.id = dir.id();
        }
    }

    /// Ends the last level, whose entries are all done, and deletes the directory itself.
    fn leave(&mut self) {
        let last = self.levels.pop().expect("a level to leave");
        // While the one below is open, its parent is one step away
        if let Some(level) = self.levels.last_mut()
            && level.dir.is_none()
            && let Some(parent) = last.dir.as_ref().and_then(P::parent)
            && level.id.is_some()
            && parent.id() == level.id
        {
            level.dir = Some(parent);
        }
        if last.keeps {
            return self.mark();
        }
        if last.is_mount {
            return self.keep(&last.name, Reason::Mount);
        }
        // Some file systems of Windows delete a directory only when it is closed
        drop(last.dir);
        if let Err(reason) = self.reopen() {
            return self.give_up_level(reason);
        }
        match self.last_dir().remove_dir(&last.name) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            // Another program put something there meanwhile, or is still deleting something:
            // Windows keeps that in the directory until its last handle is closed
            Err(e)
                if e.kind() == io::ErrorKind::DirectoryNotEmpty && last.refilled + 1 < RETRIES =>
            {
                if last.refilled > 0 {
                    // Longer each time: 1 ms to 64 ms, about 0.6 s in all
                    std::thread::sleep(Duration::from_millis(1 << (last.refilled - 1).min(6)));
                }
                self.delete(last.name, true, last.refilled + 1);
            }
            Err(e) => self.keep(&last.name, Reason::Os(e)),
        }
    }

    /// The directory of the last level, which must be open.
    fn last_dir(&self) -> &P {
        self.levels.last().map_or(&self.base, |level| {
            level.dir.as_ref().expect("opened by reopen")
        })
    }

    /// Makes sure that the directory of the last level is open: if not, goes there again by the
    /// names.
    fn reopen(&mut self) -> Result<(), Reason> {
        if self.levels.last().is_none_or(|level| level.dir.is_some()) {
            return Ok(());
        }
        // None of them is open then, as the open ones are the last ones
        let first_kept = self.levels.len().saturating_sub(KEPT_OPEN);
        let mut above: Option<P> = None;
        for at in 0..self.levels.len() {
            let level = &self.levels[at];
            let parent = match at.checked_sub(1).map(|i| &self.levels[i].dir) {
                Some(Some(dir)) => dir,
                _ => above.as_ref().unwrap_or(&self.base),
            };
            let dir = match parent.enter(&level.name, self.cross) {
                Ok(Entered::Dir { dir, .. }) if dir.id() == level.id => dir,
                Err(e) => return Err(Reason::Os(e)),
                Ok(_) => return Err(Reason::Changing),
            };
            if at < first_kept {
                above = Some(dir);
            } else {
                self.levels[at].dir = Some(dir);
            }
        }
        Ok(())
    }

    /// Leaves the last level as it is, because it cannot be reached any more. That is no failure
    /// if another program deleted it.
    fn give_up_level(&mut self, reason: Reason) {
        let level = self.levels.last_mut().expect("the base stays open");
        level.entries.clear();
        if !matches!(&reason, Reason::Os(e) if e.kind() == io::ErrorKind::NotFound) {
            self.keep_level(reason);
        }
    }

    /// Notes that the last level stays.
    fn keep_level(&mut self, reason: Reason) {
        self.mark();
        self.fail(None, reason);
    }

    /// Notes that the entry `name` of the last level stays.
    fn keep(&mut self, name: &P::Name, reason: Reason) {
        self.mark();
        self.fail(Some(name), reason);
    }

    fn mark(&mut self) {
        if let Some(level) = self.levels.last_mut() {
            level.keeps = true;
        }
    }

    /// Remembers the first failure: of the entry `name` of the last level, or of that itself.
    fn fail(&mut self, name: Option<&P::Name>, reason: Reason) {
        if self.failure.is_some() {
            return;
        }
        // The name of the first level is that of the tree
        let below = self.levels.iter().skip(1).map(|level| &level.name);
        let name = name.filter(|_| !self.levels.is_empty());
        let mut path = self.shown.clone();
        for name in below.chain(name) {
            path.push('/');
            path.push_str(&P::text(name));
        }
        let is_tree = path.len() == self.shown.len();
        self.failure = Some(match reason {
            Reason::Mount => HostError::other(format!("'{path}' is a mount point")),
            Reason::Changing => {
                let changing = "another program is changing it";
                HostError::other(if is_tree {
                    changing.to_string()
                } else {
                    format!("'{path}': {changing}")
                })
            }
            Reason::Os(e) if is_tree => P::error(&e),
            Reason::Os(e) => {
                let error = P::error(&e);
                HostError {
                    message: format!("'{path}': {}", error.fixed_text()),
                    ..error
                }
            }
        });
    }
}

/// A deletion whose steps run as the other operations of `StdFs`.
struct Steps<P: Place> {
    deletion: Arc<Mutex<Deletion<P>>>,
    inline: InlineHint,
}

impl<P: Place> TreeDeletion for Steps<P> {
    fn step(&mut self, max: usize) -> HostFuture<bool> {
        let deletion = Arc::clone(&self.deletion);
        run(&self.inline, move || {
            deletion.lock().unwrap_or_else(|e| e.into_inner()).step(max)
        })
    }
}

pub(super) fn in_steps<P: Place>(
    deletion: Deletion<P>,
    inline: InlineHint,
) -> Box<dyn TreeDeletion> {
    Box::new(Steps {
        deletion: Arc::new(Mutex::new(deletion)),
        inline,
    })
}
