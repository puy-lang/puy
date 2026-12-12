//! The Rust part of `Puy.Resources`: the unit `Puy.Resources.Native`, which the Pascal unit uses
//! in its `implementation` part (specification: `docs/spec/stdlib/Puy.Resources/README.md`).
//!
//! It reads the files of the packages through `CallCtx::resources` (embedded in the module, or
//! on the disk for `puy run`) and tells the Pascal unit which package called it.

#[puy_ext::pascal_module(unit = "Puy.Resources.Native")]
pub mod native {
    use puy_ext::prelude::*;
    use puy_ext::{ResourceInfo, Resources, check_resource_name};
    use std::sync::Arc;

    /// A name resolved against the package of its caller: `Package` is -1 when the name is a
    /// full name of a package whose files the program cannot read.
    #[pascal_record(name = "TNativeResourceName")]
    pub struct Name {
        pub package: i64,
        pub name: String,
    }

    /// What a name is: `Kind` 0 nothing, 1 a file, 2 a directory. `Digest` is the SHA-256 of an
    /// embedded file in lowercase hexadecimal, empty when there is none.
    #[pascal_record(name = "TNativeResourceInfo")]
    pub struct Info {
        pub kind: i32,
        pub size: i64,
        pub has_modified: bool,
        pub modified: i64,
        pub digest: String,
    }

    /// The bytes of a file, if it was found.
    #[pascal_record(name = "TNativeResourceBytes")]
    pub struct Bytes {
        pub found: bool,
        pub bytes: Vec<u8>,
    }

    /// An entry of a directory: a file or a directory directly in it.
    #[pascal_record(name = "TNativeResourceEntry")]
    pub struct Entry {
        pub name: String,
        pub directory: bool,
    }

    /// The package of the routine that called `Puy.Resources` (`CallCtx::caller_package`).
    #[pascal_function]
    pub fn caller_package(ctx: &mut CallCtx<'_>) -> i64 {
        ctx.caller_package().into()
    }

    /// Resolves `Name` as the program wrote it (`docs/spec/stdlib/Puy.Resources/README.md` 2):
    /// a full name `@owner/name/…` names the files of that package, any other name is from the
    /// root of `Caller`'s package. A name that is not a name of a file is
    /// `EArgumentException`; `Root` allows the root (the empty name).
    #[pascal_function]
    pub fn resolve(
        ctx: &mut CallCtx<'_>,
        caller: i64,
        name: &str,
        root: bool,
    ) -> Result<Name, PasError> {
        let (package, rest) = match name.strip_prefix('@') {
            Some(full) => {
                let mut parts = full.splitn(3, '/');
                let (owner, package) = (parts.next().unwrap_or(""), parts.next());
                let Some(package) = package.filter(|p| !owner.is_empty() && !p.is_empty()) else {
                    return Err(PasError::argument(format!(
                        "invalid resource name `{name}`: a full name starts with `@owner/name/`"
                    )));
                };
                let rest = parts.next().unwrap_or("");
                let number = ctx
                    .resources()
                    .and_then(|r| r.package(&format!("@{owner}/{package}")));
                (number.map_or(-1, i64::from), rest)
            }
            None => (caller, name),
        };
        if let Some(why) = check_resource_name(rest) {
            return Err(PasError::argument(format!(
                "invalid resource name `{name}`: {why}"
            )));
        }
        if rest.is_empty() && !root {
            return Err(PasError::argument(format!(
                "invalid resource name `{name}`: it names no file"
            )));
        }
        Ok(Name {
            package,
            name: rest.to_string(),
        })
    }

    /// The files of the program, and the package as their number.
    fn store(ctx: &mut CallCtx<'_>, package: i64) -> Option<(Arc<dyn Resources>, u32)> {
        let package = u32::try_from(package).ok()?;
        Some((ctx.resources()?, package))
    }

    /// What `Name` (resolved) is in `Package`.
    #[pascal_function]
    pub fn info(ctx: &mut CallCtx<'_>, package: i64, name: &str) -> Result<Info, PasError> {
        let found = match store(ctx, package) {
            Some((r, p)) => r.info(p, name)?,
            None => None,
        };
        Ok(match found {
            None => Info {
                kind: 0,
                size: 0,
                has_modified: false,
                modified: 0,
                digest: String::new(),
            },
            Some(ResourceInfo {
                directory,
                size,
                modified,
                digest,
            }) => Info {
                kind: if directory { 2 } else { 1 },
                size: i64::try_from(size).unwrap_or(i64::MAX),
                has_modified: modified.is_some(),
                modified: modified.unwrap_or(0),
                digest: digest.map(|d| puy_ext::hex(&d)).unwrap_or_default(),
            },
        })
    }

    /// The bytes of the file `Name` (resolved) of `Package`.
    #[pascal_function]
    pub fn read(ctx: &mut CallCtx<'_>, package: i64, name: &str) -> Result<Bytes, PasError> {
        let bytes = match store(ctx, package) {
            Some((r, p)) => r.read(p, name)?,
            None => None,
        };
        Ok(Bytes {
            found: bytes.is_some(),
            bytes: bytes.unwrap_or_default(),
        })
    }

    /// The message of a file that was not found: `` resource `…` not found ``, with what the
    /// files tell about it (`puy run`: `resources` does not name it).
    #[pascal_function]
    pub fn missing_message(
        ctx: &mut CallCtx<'_>,
        package: i64,
        name: &str,
        written: &str,
    ) -> String {
        let note = store(ctx, package).and_then(|(r, p)| r.missing_note(p, name));
        match note {
            Some(note) => format!("resource `{written}` not found: {note}"),
            None => format!("resource `{written}` not found"),
        }
    }

    /// The names of the files under the directory `Dir` (resolved) of `Package`, at any depth,
    /// in name order (from the root of the package).
    #[pascal_function]
    pub fn list(ctx: &mut CallCtx<'_>, package: i64, dir: &str) -> Result<Vec<String>, PasError> {
        match store(ctx, package) {
            Some((r, p)) => Ok(r.list(p, dir)?),
            None => Ok(Vec::new()),
        }
    }

    /// The files and directories directly in the directory `Dir` (resolved) of `Package`, in
    /// name order.
    #[pascal_function]
    pub fn entries(
        ctx: &mut CallCtx<'_>,
        package: i64,
        dir: &str,
    ) -> Result<Vec<Entry>, PasError> {
        let names = list(ctx, package, dir)?;
        let skip = if dir.is_empty() { 0 } else { dir.len() + 1 };
        let mut out: Vec<Entry> = Vec::new();
        for name in &names {
            let rest = &name[skip..];
            let (first, directory) = match rest.split_once('/') {
                Some((first, _)) => (first, true),
                None => (rest, false),
            };
            // The names under one directory follow one another
            if out.last().is_some_and(|e| e.name == first) {
                continue;
            }
            out.push(Entry {
                name: first.to_string(),
                directory,
            });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }
}
