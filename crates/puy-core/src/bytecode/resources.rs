//! The section of the embedded files (3.2, section 7; `docs/spec/build.md` chapter 5): the files
//! of the packages that `Puy.Resources` reads in a built program.

use std::sync::Arc;

use puy_host::{
    HostError, PackageTranslations, ResourceGzip, ResourceInfo, Resources, check_resource_name,
};

use super::{LoadError, Reader, Writer};

/// The boundary the contents of the files are put at, from the start of the section.
const CONTENT_ALIGN: usize = 8;

/// A file of the section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceFile {
    /// The number of its package (an index into [`ResourceSection::packages`]).
    pub package: u32,
    /// Its name from the root of its package, with `/` between the parts.
    pub name: String,
    /// Where the bytes it is kept as are, from the start of the section, and how many there are.
    pub start: u32,
    pub len: u32,
    /// The SHA-256 of the bytes it is kept as.
    pub digest: [u8; 32],
    /// How it is kept, and its contents when they are not the bytes it is kept as.
    pub encoding: ResourceEncoding,
}

/// How a file of the section is kept (`docs/spec/build.md` 5.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceEncoding {
    /// Its bytes are its contents.
    Identity,
    /// Its bytes are one gzip member of its contents, of `size` bytes whose SHA-256 is `digest`.
    Gzip { size: u64, digest: [u8; 32] },
}

impl ResourceEncoding {
    /// The number the section writes for it.
    fn code(self) -> u32 {
        match self {
            ResourceEncoding::Identity => 0,
            ResourceEncoding::Gzip { .. } => 1,
        }
    }
}

impl ResourceFile {
    /// The size of its contents.
    pub fn size(&self) -> u64 {
        match self.encoding {
            ResourceEncoding::Identity => self.len.into(),
            ResourceEncoding::Gzip { size, .. } => size,
        }
    }

    /// The SHA-256 of its contents.
    pub fn content_digest(&self) -> [u8; 32] {
        match self.encoding {
            ResourceEncoding::Identity => self.digest,
            ResourceEncoding::Gzip { digest, .. } => digest,
        }
    }
}

/// The section of the embedded files: the names of the packages, then the table of the files
/// (by package, then by the bytes of the name) and their bytes, which are read from the encoded
/// section when the program asks for them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceSection {
    /// The names of the packages by their numbers (0 is the package of the program; empty when
    /// it has no name).
    pub packages: Vec<String>,
    /// The folder of the translations of each package (`docs/spec/packages.md` 10.4; empty when
    /// it writes no `[translations]`), as many as [`ResourceSection::packages`].
    pub translations: Vec<String>,
    pub files: Vec<ResourceFile>,
    /// The encoded section.
    data: Arc<[u8]>,
}

/// A file to put in a section ([`ResourceSection::new`]).
#[derive(Debug, Clone)]
pub struct NewResource {
    pub package: u32,
    pub name: String,
    /// The bytes it is kept as.
    pub bytes: Vec<u8>,
    /// The SHA-256 of `bytes` (the compiler has no hash of its own: the caller computes it).
    pub digest: [u8; 32],
    /// How `bytes` keep its contents.
    pub encoding: ResourceEncoding,
}

impl ResourceSection {
    /// The section of `files` of the packages named `packages`, whose folders of translations
    /// are `translations` (empty: none; missing ones are empty), sorted by package and name (a
    /// name given twice for one package keeps its first file).
    pub fn new(
        packages: Vec<String>,
        mut translations: Vec<String>,
        mut files: Vec<NewResource>,
    ) -> ResourceSection {
        files.sort_by(|a, b| (a.package, &a.name).cmp(&(b.package, &b.name)));
        files.dedup_by(|b, a| a.package == b.package && a.name == b.name);
        translations.resize(packages.len(), String::new());
        let mut w = Writer { buf: Vec::new() };
        w.u32(packages.len() as u32);
        for (p, t) in packages.iter().zip(&translations) {
            w.lp_utf8(p);
            w.lp_utf8(t);
        }
        w.u32(files.len() as u32);
        // The table, with the places of the contents written once they are known
        let mut places = Vec::with_capacity(files.len());
        for f in &files {
            w.u32(f.package);
            w.lp_utf8(&f.name);
            w.u32(f.encoding.code());
            places.push(w.buf.len());
            w.u32(0);
            w.u32(f.bytes.len() as u32);
            w.buf.extend_from_slice(&f.digest);
            if let ResourceEncoding::Gzip { size, digest } = f.encoding {
                w.buf.extend_from_slice(&size.to_le_bytes());
                w.buf.extend_from_slice(&digest);
            }
        }
        let mut out = Vec::with_capacity(files.len());
        for (f, place) in files.into_iter().zip(places) {
            while !w.buf.len().is_multiple_of(CONTENT_ALIGN) {
                w.buf.push(0);
            }
            let start = w.buf.len() as u32;
            w.buf[place..place + 4].copy_from_slice(&start.to_le_bytes());
            w.buf.extend_from_slice(&f.bytes);
            out.push(ResourceFile {
                package: f.package,
                name: f.name,
                start,
                len: f.bytes.len() as u32,
                digest: f.digest,
                encoding: f.encoding,
            });
        }
        ResourceSection {
            packages,
            translations,
            files: out,
            data: w.buf.into(),
        }
    }

    pub(super) fn encode(&self) -> &[u8] {
        &self.data
    }

    /// Reads and checks the section (3.3): the packages of the files exist, the names are names
    /// of files, in order and not repeated, and the contents are at the boundary, inside the
    /// section and after the table, one after another.
    pub(super) fn decode(buf: &[u8]) -> Result<ResourceSection, LoadError> {
        let bad = |m: String| LoadError::Invalid(format!("resource section: {m}"));
        let mut r = Reader { buf, pos: 0 };
        let n = r.count("package")?;
        let mut packages = Vec::with_capacity(n);
        let mut translations = Vec::with_capacity(n);
        for _ in 0..n {
            packages.push(r.lp_utf8()?);
            let dir = r.lp_utf8()?;
            if !dir.is_empty() && check_resource_name(&dir).is_some() {
                return Err(bad(format!("`{dir}` is not a name of a folder")));
            }
            translations.push(dir);
        }
        let n = r.count("resource")?;
        let mut files: Vec<ResourceFile> = Vec::with_capacity(n);
        for _ in 0..n {
            let package = r.u32()?;
            let name = r.lp_utf8()?;
            let code = r.u32()?;
            let start = r.u32()?;
            let len = r.u32()?;
            let digest: [u8; 32] = r.bytes(32)?.try_into().expect("32 bytes were read");
            let encoding = match code {
                0 => ResourceEncoding::Identity,
                1 => {
                    let size = u64::from_le_bytes(r.bytes(8)?.try_into().expect("8 bytes"));
                    let digest: [u8; 32] = r.bytes(32)?.try_into().expect("32 bytes were read");
                    ResourceEncoding::Gzip { size, digest }
                }
                _ => return Err(bad(format!("`{name}` is kept in the unknown way {code}"))),
            };
            if package as usize >= packages.len() {
                return Err(bad(format!("`{name}` has no package {package}")));
            }
            if name.is_empty() || check_resource_name(&name).is_some() {
                return Err(bad(format!("`{name}` is not a name of a file")));
            }
            if files
                .last()
                .is_some_and(|last| (last.package, &last.name) >= (package, &name))
            {
                return Err(bad(format!("`{name}` is out of order")));
            }
            files.push(ResourceFile {
                package,
                name,
                start,
                len,
                digest,
                encoding,
            });
        }
        let mut end = r.pos;
        for f in &files {
            let start = f.start as usize;
            let stop = start
                .checked_add(f.len as usize)
                .filter(|&stop| stop <= buf.len());
            if !start.is_multiple_of(CONTENT_ALIGN) || start < end || stop.is_none() {
                return Err(bad(format!("the bytes of `{}` are out of place", f.name)));
            }
            end = stop.expect("checked above");
        }
        Ok(ResourceSection {
            packages,
            translations,
            files,
            data: buf.into(),
        })
    }

    /// The bytes of a file of the section.
    pub fn bytes(&self, f: &ResourceFile) -> &[u8] {
        &self.data[f.start as usize..f.start as usize + f.len as usize]
    }

    /// The file `name` of `package`.
    fn file(&self, package: u32, name: &str) -> Option<&ResourceFile> {
        self.files
            .binary_search_by(|f| (f.package, f.name.as_str()).cmp(&(package, name)))
            .ok()
            .map(|i| &self.files[i])
    }

    /// The files of `package` under the directory `dir` (`""`: all): the names that start with
    /// `dir/` follow one another in the order of the bytes, from `dir/` itself (a name such as
    /// `dir-old/…` or `dir.txt` comes between `dir` and `dir/`).
    fn under(&self, package: u32, dir: &str) -> &[ResourceFile] {
        let prefix = if dir.is_empty() {
            String::new()
        } else {
            format!("{dir}/")
        };
        let first = self
            .files
            .partition_point(|f| (f.package, f.name.as_str()) < (package, prefix.as_str()));
        let rest = &self.files[first..];
        let count = rest
            .iter()
            .take_while(|f| f.package == package && f.name.starts_with(&prefix))
            .count();
        &rest[..count]
    }
}

impl Resources for ResourceSection {
    fn package(&self, name: &str) -> Option<u32> {
        self.packages
            .iter()
            .position(|p| !p.is_empty() && p == name)
            .map(|i| i as u32)
    }

    fn info(&self, package: u32, name: &str) -> Result<Option<ResourceInfo>, HostError> {
        if let Some(f) = self.file(package, name).filter(|_| !name.is_empty()) {
            return Ok(Some(ResourceInfo {
                directory: false,
                size: f.size(),
                modified: None,
                digest: Some(f.content_digest()),
                gzip: match f.encoding {
                    ResourceEncoding::Identity => None,
                    ResourceEncoding::Gzip { .. } => Some(ResourceGzip {
                        size: f.len.into(),
                        digest: f.digest,
                    }),
                },
            }));
        }
        let directory = name.is_empty() || !self.under(package, name).is_empty();
        Ok(directory.then_some(ResourceInfo {
            directory: true,
            size: 0,
            modified: None,
            digest: None,
            gzip: None,
        }))
    }

    fn read(&self, package: u32, name: &str) -> Result<Option<Vec<u8>>, HostError> {
        Ok(self.file(package, name).map(|f| self.bytes(f).to_vec()))
    }

    fn list(&self, package: u32, dir: &str) -> Result<Vec<String>, HostError> {
        Ok(self
            .under(package, dir)
            .iter()
            .map(|f| f.name.clone())
            .collect())
    }

    fn translations(&self) -> Vec<PackageTranslations> {
        self.translations
            .iter()
            .zip(&self.packages)
            .enumerate()
            .filter(|(_, (t, _))| !t.is_empty())
            .map(|(i, (t, name))| PackageTranslations {
                package: i as u32,
                name: name.clone(),
                dir: t.clone(),
            })
            .collect()
    }
}

/// The lines of the section in the `bytecode` dump (`docs/spec/bytecode.md` 5.2).
pub(super) fn disassemble(s: &ResourceSection, out: &mut String) {
    use std::fmt::Write;
    out.push_str(".resources\n");
    for (i, (p, t)) in s.packages.iter().zip(&s.translations).enumerate() {
        let _ = write!(
            out,
            "  package {i} {}",
            crate::source::debug_text(p.as_bytes())
        );
        if !t.is_empty() {
            let _ = write!(
                out,
                " translations={}",
                crate::source::debug_text(t.as_bytes())
            );
        }
        out.push('\n');
    }
    let hex = |d: &[u8; 32]| -> String { d.iter().map(|b| format!("{b:02x}")).collect() };
    for f in &s.files {
        let _ = write!(
            out,
            "  {} {} size={} sha256={}",
            f.package,
            crate::source::debug_text(f.name.as_bytes()),
            f.size(),
            hex(&f.content_digest())
        );
        if let ResourceEncoding::Gzip { .. } = f.encoding {
            let _ = write!(out, " gzip={} gzip_sha256={}", f.len, hex(&f.digest));
        }
        out.push('\n');
    }
}

#[cfg(test)]
mod tests {
    use super::{NewResource, ResourceEncoding, ResourceSection};
    use puy_host::Resources;

    fn file(package: u32, name: &str, bytes: &[u8]) -> NewResource {
        NewResource {
            package,
            name: name.into(),
            bytes: bytes.to_vec(),
            digest: [bytes.len() as u8; 32],
            encoding: ResourceEncoding::Identity,
        }
    }

    /// A file kept as the gzip bytes `bytes` of contents of `size` bytes.
    fn gzip_file(package: u32, name: &str, bytes: &[u8], size: u64) -> NewResource {
        NewResource {
            encoding: ResourceEncoding::Gzip {
                size,
                digest: [0xcc; 32],
            },
            ..file(package, name, bytes)
        }
    }

    fn sample() -> ResourceSection {
        ResourceSection::new(
            vec!["@acme/app".into(), "@acme/tz".into()],
            vec![String::new(), "locales".into()],
            vec![
                file(0, "templates/page.html", b"<p>"),
                file(1, "data/zones.bin", b"zz"),
                file(0, "a.txt", b"hello"),
                file(0, "templates/x/y.txt", b""),
                file(0, "templatesX", b"no"),
                // Before `templates/` in the order of the bytes (`-` and `.` are below `/`)
                file(0, "templates-old/z.txt", b"old"),
                file(0, "templates.txt", b"t"),
            ],
        )
    }

    // The section is read back as it was written, its contents at the boundary of 8 bytes.
    #[test]
    fn round_trip() {
        let s = sample();
        let back = ResourceSection::decode(s.encode()).expect("a section that was written");
        assert_eq!(back, s);
        let names: Vec<_> = s
            .files
            .iter()
            .map(|f| (f.package, f.name.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                (0, "a.txt"),
                (0, "templates-old/z.txt"),
                (0, "templates.txt"),
                (0, "templates/page.html"),
                (0, "templates/x/y.txt"),
                (0, "templatesX"),
                (1, "data/zones.bin"),
            ]
        );
        for f in &s.files {
            assert_eq!(f.start % 8, 0, "{}", f.name);
        }
        assert_eq!(s.bytes(&s.files[0]), b"hello");
    }

    // Files are found by package and name; a directory is a name some file is under.
    #[test]
    fn lookups() {
        let s = sample();
        assert_eq!(s.package("@acme/tz"), Some(1));
        assert_eq!(s.package(""), None);
        assert_eq!(s.read(0, "a.txt").unwrap().as_deref(), Some(&b"hello"[..]));
        assert_eq!(s.read(1, "a.txt").unwrap(), None);
        assert_eq!(s.read(0, "templates").unwrap(), None);
        let dir = s.info(0, "templates").unwrap().expect("a directory");
        assert!(dir.directory);
        assert!(s.info(0, "").unwrap().expect("the root").directory);
        assert_eq!(s.info(0, "template").unwrap(), None);
        let f = s.info(0, "a.txt").unwrap().expect("a file");
        assert_eq!((f.directory, f.size, f.digest), (false, 5, Some([5; 32])));
        assert_eq!(
            s.list(0, "templates").unwrap(),
            ["templates/page.html", "templates/x/y.txt"]
        );
        assert_eq!(s.list(1, "").unwrap(), ["data/zones.bin"]);
        let t = &s.translations()[..];
        assert_eq!(
            t.iter()
                .map(|t| (t.package, t.name.as_str(), t.dir.as_str()))
                .collect::<Vec<_>>(),
            [(1, "@acme/tz", "locales")]
        );
    }

    // The dump shows the packages, then each file with its package, size and SHA-256.
    #[test]
    fn dump_lines() {
        let s = ResourceSection::new(
            vec!["@acme/app".into(), "@acme/ui".into()],
            vec![String::new(), "locales".into()],
            vec![file(0, "b.txt", b"hi"), file(0, "a dir/x", b"")],
        );
        let mut out = String::new();
        super::disassemble(&s, &mut out);
        let two = "02".repeat(32);
        let zero = "00".repeat(32);
        assert_eq!(
            out,
            format!(
                ".resources\n  package 0 \"@acme/app\"\n  package 1 \"@acme/ui\" translations=\"locales\"\n  0 \"a dir/x\" size=0 sha256={zero}\n  0 \"b.txt\" size=2 sha256={two}\n"
            )
        );
    }

    // A file kept as gzip is read back with its contents' size and SHA-256: `info` gives those
    // and the gzip bytes' own, `read` the gzip bytes, and the dump shows both.
    #[test]
    fn gzip_files() {
        let s = ResourceSection::new(
            vec![String::new()],
            Vec::new(),
            vec![
                gzip_file(0, "app.js", b"gz", 1000),
                file(0, "a.txt", b"hello"),
            ],
        );
        let back = ResourceSection::decode(s.encode()).expect("a section that was written");
        assert_eq!(back, s);
        let f = s.info(0, "app.js").unwrap().expect("a file");
        assert_eq!((f.size, f.digest), (1000, Some([0xcc; 32])));
        let g = f.gzip.expect("kept as gzip");
        assert_eq!((g.size, g.digest), (2, [2; 32]));
        assert_eq!(s.info(0, "a.txt").unwrap().expect("a file").gzip, None);
        assert_eq!(s.read(0, "app.js").unwrap().as_deref(), Some(&b"gz"[..]));
        let mut out = String::new();
        super::disassemble(&s, &mut out);
        assert_eq!(
            out,
            format!(
                ".resources\n  package 0 \"\"\n  0 \"a.txt\" size=5 sha256={}\n  0 \"app.js\" size=1000 sha256={} gzip=2 gzip_sha256={}\n",
                "05".repeat(32),
                "cc".repeat(32),
                "02".repeat(32)
            )
        );
    }

    // A section that keeps a file in a way it does not know is not loaded.
    #[test]
    fn unknown_encoding() {
        let s = ResourceSection::new(
            vec![String::new()],
            Vec::new(),
            vec![file(0, "kept.txt", b"x")],
        );
        let mut bytes = s.encode().to_vec();
        // The way follows the name (8 bytes, no padding)
        let at = bytes.windows(8).position(|w| w == b"kept.txt").unwrap() + 8;
        bytes[at] = 7;
        let e = ResourceSection::decode(&bytes).unwrap_err().to_string();
        assert!(e.contains("unknown way 7"), "{e}");
    }

    // A section whose folder of translations is not a name of a folder is not loaded.
    #[test]
    fn invalid_translation_folder() {
        let s = sample();
        let mut bytes = s.encode().to_vec();
        let at = bytes.windows(7).position(|w| w == b"locales").unwrap();
        bytes[at..at + 7].copy_from_slice(b"../xyzw");
        let e = ResourceSection::decode(&bytes).unwrap_err().to_string();
        assert!(e.contains("is not a name of a folder"), "{e}");
    }

    // A section whose names are out of order, or whose contents overlap, is not loaded.
    #[test]
    fn wrong_sections() {
        let s = sample();
        let mut bytes = s.encode().to_vec();
        // Swap the first letters of `a.txt` and `templates/page.html`
        let a = bytes.windows(5).position(|w| w == b"a.txt").unwrap();
        let t = bytes.windows(9).position(|w| w == b"templates").unwrap();
        bytes.swap(a, t);
        let e = ResourceSection::decode(&bytes).unwrap_err().to_string();
        assert!(e.contains("out of order"), "{e}");
        let mut bytes = s.encode().to_vec();
        // The second file starts where the first does
        let name = b"templates/page.html";
        // The name is padded to 20 bytes, and the start follows it and the way it is kept
        let at = bytes.windows(name.len()).position(|w| w == name).unwrap() + 24;
        let first_start = s.files[0].start.to_le_bytes();
        bytes[at..at + 4].copy_from_slice(&first_start);
        let e = ResourceSection::decode(&bytes).unwrap_err().to_string();
        assert!(e.contains("out of place"), "{e}");
    }
}
