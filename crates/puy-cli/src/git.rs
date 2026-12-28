//! Git dependencies (`docs/spec/packages.md` 6.7): puy runs the `git` command and has no Git of
//! its own (`docs/design/packages.md` 6.6). A repository is fetched into a bare repository of the
//! cache (`<cache>/git/db/<hash of the URL>`), and the commit used is kept as an archive
//! (`<cache>/git/archives/<hash of the URL>/<commit>.tar.gz`), read without extracting it like
//! the archives of the repositories.

use crate::archive::Archive;
use crate::manifest::GitRef;
use std::path::{Path, PathBuf};

/// The part of the cache's paths for `url`.
fn url_hash(url: &str) -> String {
    crate::archive::sha256_hex(url.as_bytes())[..32].to_string()
}

/// Runs `git` with `args` (in English, never asking for a password); its standard output, or
/// the reason it failed.
fn git(args: &[&std::ffi::OsStr]) -> Result<Vec<u8>, String> {
    #[cfg(target_os = "wasi")]
    {
        let _ = args;
        Err("`git` cannot be run on this target".to_string())
    }
    #[cfg(not(target_os = "wasi"))]
    {
        let out = std::process::Command::new("git")
            .args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LC_ALL", "C")
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::NotFound {
                    "`git` was not found; install Git or put it on PATH".to_string()
                } else {
                    format!(
                        "cannot run `git`: {}",
                        puy_host::HostError::from_io(&e).fixed_text()
                    )
                }
            })?;
        if out.status.success() {
            return Ok(out.stdout);
        }
        let stderr = String::from_utf8_lossy(&out.stderr);
        let line = stderr
            .lines()
            .rev()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("`git` failed");
        let line = line
            .strip_prefix("fatal: ")
            .or_else(|| line.strip_prefix("error: "))
            .unwrap_or(line);
        Err(line.to_string())
    }
}

/// [`git`] in the bare repository `db`. Named with `--git-dir`: with `safe.bareRepository=explicit`
/// Git does not use a bare repository it only finds in the current folder.
fn git_db(db: &Path, args: &[&std::ffi::OsStr]) -> Result<Vec<u8>, String> {
    git(&[&[os("--git-dir"), db.as_os_str()], args].concat())
}

fn os(s: &str) -> &std::ffi::OsStr {
    std::ffi::OsStr::new(s)
}

/// The bare repository of the cache for `url`, made when there is none.
pub fn db(cache: &Path, url: &str) -> Result<PathBuf, String> {
    let dir = cache.join("git").join("db").join(url_hash(url));
    if dir.join("HEAD").exists() {
        crate::cache::touch_dir(&dir);
        return Ok(dir);
    }
    let parent = dir.parent().expect("a directory under the cache");
    std::fs::create_dir_all(parent).map_err(|e| {
        format!(
            "cannot write `{}`: {}",
            parent.display(),
            puy_host::HostError::from_io(&e).fixed_text()
        )
    })?;
    // Made aside and renamed, so that another puy never sees half a repository
    let tmp = parent.join(format!(
        "{}.tmp{}",
        url_hash(url),
        crate::temporary::process_number()
    ));
    let _ = std::fs::remove_dir_all(&tmp);
    git(&[os("init"), os("--quiet"), os("--bare"), tmp.as_os_str()])?;
    if std::fs::rename(&tmp, &dir).is_err() {
        let _ = std::fs::remove_dir_all(&tmp);
        if !dir.join("HEAD").exists() {
            return Err(format!("cannot make `{}`", dir.display()));
        }
    }
    crate::cache::touch_dir(&dir);
    Ok(dir)
}

/// Whether `db` has the commit `commit`.
pub fn has_commit(db: &Path, commit: &str) -> bool {
    resolve(db, commit).is_some_and(|c| c == commit)
}

/// The commit `name` names in `db`.
fn resolve(db: &Path, name: &str) -> Option<String> {
    let spec = format!("{name}^{{commit}}");
    let out = git_db(
        db,
        &[
            os("rev-parse"),
            os("--verify"),
            os("--quiet"),
            os("--end-of-options"),
            os(&spec),
        ],
    )
    .ok()?;
    let commit = String::from_utf8_lossy(&out).trim().to_string();
    (!commit.is_empty()).then_some(commit)
}

/// Fetches `refspecs` of `url` into `db`.
fn fetch_refs(db: &Path, url: &str, refspecs: &[&str]) -> Result<(), String> {
    let mut args = vec![
        os("fetch"),
        os("--quiet"),
        os("--no-tags"),
        os("--force"),
        os("--"),
        os(url),
    ];
    args.extend(refspecs.iter().map(|r| os(r)));
    git_db(db, &args).map(|_| ())
}

/// Whether a tag or branch name can be put in a refspec as it is.
fn plain_ref(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(['-', '/'])
        && !name.contains(['*', ':', '^', '~', '?', '[', '\\', ' '])
        && !name.contains("..")
        && !name.chars().any(char::is_control)
}

/// Fetches what `reference` names in `url` into `db`, and gives its commit.
pub fn fetch(db: &Path, url: &str, reference: &GitRef) -> Result<String, String> {
    let (refspec, local) = match reference {
        GitRef::Head => (
            "+HEAD:refs/puy/head".to_string(),
            "refs/puy/head".to_string(),
        ),
        GitRef::Tag(t) | GitRef::Branch(t) if !plain_ref(t) => {
            return Err(format!("`{t}` is not a name of a tag or branch"));
        }
        GitRef::Tag(t) => (
            format!("+refs/tags/{t}:refs/puy/tags/{t}"),
            format!("refs/puy/tags/{t}"),
        ),
        GitRef::Branch(b) => (
            format!("+refs/heads/{b}:refs/puy/heads/{b}"),
            format!("refs/puy/heads/{b}"),
        ),
        GitRef::Rev(r) => return fetch_rev(db, url, r),
    };
    fetch_refs(db, url, &[&refspec])?;
    resolve(db, &local).ok_or_else(|| format!("`{local}` is not a commit"))
}

/// A revision: known already, or among the branches and tags, or a full commit fetched alone.
fn fetch_rev(db: &Path, url: &str, rev: &str) -> Result<String, String> {
    if !plain_ref(rev) {
        return Err(format!("`{rev}` is not a revision"));
    }
    if let Some(c) = resolve(db, rev) {
        return Ok(c);
    }
    fetch_refs(
        db,
        url,
        &[
            "+refs/heads/*:refs/puy/heads/*",
            "+refs/tags/*:refs/puy/tags/*",
        ],
    )?;
    if let Some(c) = resolve(db, rev) {
        return Ok(c);
    }
    let full = matches!(rev.len(), 40 | 64) && rev.bytes().all(|b| b.is_ascii_hexdigit());
    if full
        && fetch_refs(db, url, &[rev]).is_ok()
        && let Some(c) = resolve(db, rev)
    {
        return Ok(c);
    }
    Err(format!("the revision `{rev}` is not in `{url}`"))
}

/// The file `path` of the commit `commit`, `None` when the commit has none.
pub fn file_at(db: &Path, commit: &str, path: &str) -> Result<Option<Vec<u8>>, String> {
    let spec = format!("{commit}:{path}");
    let listed = git_db(
        db,
        &[
            os("ls-tree"),
            os("--name-only"),
            os(commit),
            os("--"),
            os(path),
        ],
    )?;
    if listed.is_empty() {
        return Ok(None);
    }
    git_db(db, &[os("show"), os(&spec)]).map(Some)
}

/// The archive of the commit `commit` of `url` (fetched into `db`): kept in the cache in the
/// form of the archives of the repositories, and read from there. Whether it was made now.
pub fn archive(
    cache: &Path,
    url: &str,
    db: &Path,
    commit: &str,
) -> Result<(Archive, bool), String> {
    let dir = cache.join("git").join("archives").join(url_hash(url));
    let file = dir.join(format!("{commit}.tar.gz"));
    if let Ok(bytes) = std::fs::read(&file) {
        crate::cache::touch(&file);
        return Archive::read(&bytes).map(|a| (a, false));
    }
    let tar = git_db(db, &[os("archive"), os("--format=tar"), os(commit)])?;
    // Read with the rules of the archives (no links, no paths out of the package), and written
    // again in their form
    let archive = Archive::read(&puy_stdlib_ext::gzip::compress(&tar))?;
    let bytes = archive.write()?;
    let cannot = |e: std::io::Error, p: &Path| {
        format!(
            "cannot write `{}`: {}",
            p.display(),
            puy_host::HostError::from_io(&e).fixed_text()
        )
    };
    std::fs::create_dir_all(&dir).map_err(|e| cannot(e, &dir))?;
    crate::deps::write_atomically(&file, &bytes).map_err(|e| cannot(e, &file))?;
    Ok((archive, true))
}

#[cfg(test)]
mod tests {
    use super::plain_ref;

    // The names put in a refspec as they are; the others are refused before Git sees them.
    #[test]
    fn names_of_refs() {
        for (name, plain) in [
            ("v1.2.0", true),
            ("release/1.x", true),
            ("-x", false),
            ("a:b", false),
            ("a*", false),
            ("a..b", false),
            ("", false),
        ] {
            assert_eq!(plain_ref(name), plain, "{name}");
        }
    }
}
