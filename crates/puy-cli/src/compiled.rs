//! The cache of compiled programs (`docs/spec/packages.md` 13): `puy run` and `puy test` keep the
//! module (`.puyc`) of a compilation without diagnostics, and run it again while nothing it was
//! made from has changed.
//!
//! The cache has two levels. The *entry key* hashes what is known before compiling: this build of
//! the toolchain, the command, the working directory, the files passed and the options of the
//! compilation. It names the directory `build/<entry key>/`, which holds one file: the record of
//! everything the compiler asked the source provider (each read, listing and real path with a
//! hash of its answer), then the module. A later run asks the provider the same questions; when
//! every answer has the same hash, the module is used without compiling. Otherwise the program
//! is compiled again and the file replaced, so an entry never holds more than one module.

use std::path::PathBuf;

use puy_core::bytecode::Module;
use puy_core::driver::CompileOptions;
use puy_core::source::SourceProvider;
use puy_host::HostError;

/// The first line of the file of an entry (the version of its layout).
const MAGIC: &str = "puy-compiled 1";

/// The file of an entry, in its directory.
const FILE: &str = "compiled";

/// One question the compiler asked the source provider (or a file passed to the command), with
/// the hash of the answer.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Question {
    kind: Ask,
    path: String,
    answer: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ask {
    /// A file passed to the command, read before compiling
    Input,
    Read,
    List,
    ListWithLinks,
    Canonicalize,
}

impl Ask {
    fn word(self) -> &'static str {
        match self {
            Ask::Input => "input",
            Ask::Read => "read",
            Ask::List => "list",
            Ask::ListWithLinks => "links",
            Ask::Canonicalize => "real",
        }
    }

    fn from_word(word: &str) -> Option<Ask> {
        [
            Ask::Input,
            Ask::Read,
            Ask::List,
            Ask::ListWithLinks,
            Ask::Canonicalize,
        ]
        .into_iter()
        .find(|a| a.word() == word)
    }
}

/// The hash of an answer: SHA-256 of a tag and the answer's bytes, so that a file and a failure
/// whose texts are equal still differ.
fn answer_hash(answer: Result<&[u8], &HostError>) -> String {
    let mut ctx = ring::digest::Context::new(&ring::digest::SHA256);
    match answer {
        Ok(bytes) => {
            ctx.update(b"ok\0");
            ctx.update(bytes);
        }
        Err(e) => {
            ctx.update(b"error\0");
            ctx.update(format!("{e:?}").as_bytes());
        }
    }
    puy_host::hex(ctx.finish().as_ref())
}

/// The bytes of a list of paths, for its hash.
fn list_bytes(paths: &[String]) -> Vec<u8> {
    let mut out = Vec::new();
    for p in paths {
        out.extend_from_slice(p.as_bytes());
        out.push(0);
    }
    out
}

/// A source provider that records what the compiler asks `inner` (in the order asked; a question
/// asked again is recorded once).
pub struct Recorder<'a> {
    inner: &'a mut dyn SourceProvider,
    questions: Vec<Question>,
}

impl<'a> Recorder<'a> {
    pub fn new(inner: &'a mut dyn SourceProvider) -> Self {
        Recorder {
            inner,
            questions: Vec::new(),
        }
    }

    fn record(&mut self, kind: Ask, path: &str, answer: String) {
        if !self
            .questions
            .iter()
            .any(|q| q.kind == kind && q.path == path)
        {
            self.questions.push(Question {
                kind,
                path: path.to_string(),
                answer,
            });
        }
    }
}

impl SourceProvider for Recorder<'_> {
    fn read(&mut self, path: &str) -> Result<Vec<u8>, HostError> {
        let r = self.inner.read(path);
        self.record(Ask::Read, path, answer_hash(r.as_ref().map(Vec::as_slice)));
        r
    }

    fn list(&mut self, dir: &str) -> Result<Vec<String>, HostError> {
        let r = self.inner.list(dir);
        let bytes = r.as_ref().map(|l| list_bytes(l));
        self.record(
            Ask::List,
            dir,
            answer_hash(bytes.as_deref().map_err(|e| *e)),
        );
        r
    }

    fn list_with_links(&mut self, dir: &str) -> Result<(Vec<String>, Vec<String>), HostError> {
        let r = self.inner.list_with_links(dir);
        let bytes = r.as_ref().map(|(files, links)| {
            let mut b = list_bytes(files);
            b.push(1);
            b.extend(list_bytes(links));
            b
        });
        self.record(
            Ask::ListWithLinks,
            dir,
            answer_hash(bytes.as_deref().map_err(|e| *e)),
        );
        r
    }

    fn canonicalize(&mut self, path: &str) -> Result<String, HostError> {
        let r = self.inner.canonicalize(path);
        self.record(
            Ask::Canonicalize,
            path,
            answer_hash(r.as_ref().map(String::as_bytes)),
        );
        r
    }
}

/// Asks `provider` the question again: the hash of its answer now.
fn ask_again(q: &Question, provider: &mut dyn SourceProvider) -> String {
    match q.kind {
        // The files passed are compared by the caller (their bytes are in memory)
        Ask::Input => String::new(),
        Ask::Read => answer_hash(provider.read(&q.path).as_ref().map(Vec::as_slice)),
        Ask::List => {
            let bytes = provider.list(&q.path).map(|l| list_bytes(&l));
            answer_hash(bytes.as_ref().map(Vec::as_slice))
        }
        Ask::ListWithLinks => {
            let bytes = provider.list_with_links(&q.path).map(|(files, links)| {
                let mut b = list_bytes(&files);
                b.push(1);
                b.extend(list_bytes(&links));
                b
            });
            answer_hash(bytes.as_ref().map(Vec::as_slice))
        }
        Ask::Canonicalize => answer_hash(
            provider
                .canonicalize(&q.path)
                .as_ref()
                .map(|s| s.as_bytes()),
        ),
    }
}

/// What makes the entry key, written into a hash as it is given.
pub struct Key {
    ctx: ring::digest::Context,
    /// The files passed to the command, with their bytes (`Ask::Input`)
    inputs: Vec<(String, String)>,
}

impl Key {
    /// The key of a compilation by `command` (`run` or `test`), or `None` when the cache is not
    /// used: no cache directory, or no identity of this toolchain (its executable cannot be
    /// found, as on WASI).
    pub fn new(command: &str) -> Option<Key> {
        let identity = toolchain_identity()?;
        let cwd = std::env::current_dir().ok()?;
        let mut key = Key {
            ctx: ring::digest::Context::new(&ring::digest::SHA256),
            inputs: Vec::new(),
        };
        key.add(MAGIC);
        key.add(&identity);
        key.add(command);
        key.add(&cwd.to_string_lossy());
        Some(key)
    }

    /// Adds a part (its length first, so that the parts cannot run into each other).
    fn add(&mut self, part: &str) {
        self.ctx.update(&(part.len() as u64).to_le_bytes());
        self.ctx.update(part.as_bytes());
    }

    /// Adds a file passed to the command (its path to the key, its bytes to the record).
    pub fn input(&mut self, path: &str, bytes: &[u8]) {
        self.add("input");
        self.add(path);
        self.inputs.push((path.to_string(), answer_hash(Ok(bytes))));
    }

    /// Adds a text that the compilation depends on (the name of a test unit, the prefix of the
    /// package's paths).
    pub fn text(&mut self, what: &str, text: &str) {
        self.add(what);
        self.add(text);
    }

    /// Adds the options of the compilation. Their `Debug` form holds every field that changes
    /// the module; the bytes of the extra files are hashed.
    pub fn options(&mut self, co: &CompileOptions) {
        self.add(&format!("{:?}", co.build));
        self.add(&format!("{:?}", co.extra_diagnostics));
        self.add(&format!("{:?}", co.script_name));
        for (path, bytes) in &co.extra_files {
            self.add(path);
            self.add(&answer_hash(Ok(bytes)));
        }
        self.add(&format!("{:?}", co.package));
        self.add(&format!("{}", co.run));
        self.add(&format!("{}", co.variable_dump));
        self.add(&format!("{}", co.coverage));
        self.add(&format!("{:?}", co.build_info));
        self.add(&format!("{:?}", co.resources.is_some()));
        // The extensions the runtime carries (`docs/spec/extensions.md` 4)
        for ext in co.extensions.iter() {
            self.add(&format!(
                "{} {:016x} {}",
                ext.unit,
                ext.fingerprint,
                co.extensions.is_internal(ext.unit)
            ));
        }
    }

    /// The entry of the key in the cache, or `None` without a cache directory.
    pub fn entry(self) -> Option<Entry> {
        let dir = crate::cache::dir()?
            .join("build")
            .join(puy_host::hex(self.ctx.finish().as_ref()));
        Some(Entry {
            dir,
            inputs: self.inputs,
        })
    }
}

/// This build of the toolchain (`docs/spec/packages.md` 13): its version, the commit it was built
/// from and whether the tree was dirty (`build.rs`), and the size and modification time of its
/// executable, so that building it again from changed sources changes the key even when the
/// commit is the same. `None` when the executable cannot be found.
fn toolchain_identity() -> Option<String> {
    identity_of(&crate::own_executable().ok()?)
}

/// [`toolchain_identity`] with the executable `exe`.
fn identity_of(exe: &std::path::Path) -> Option<String> {
    let meta = std::fs::metadata(exe).ok()?;
    let time = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    Some(format!(
        "{} {} {} {} {}.{:09}",
        puy_core::VERSION,
        env!("PUY_COMMIT"),
        env!("PUY_DIRTY"),
        meta.len(),
        time.as_secs(),
        time.subsec_nanos()
    ))
}

/// The place in the cache of one entry key.
pub struct Entry {
    dir: PathBuf,
    inputs: Vec<(String, String)>,
}

impl Entry {
    fn file(&self) -> PathBuf {
        self.dir.join(FILE)
    }

    /// The module of the entry, decoded, when every question of its record has the same answer
    /// through `provider` now. A module that does not decode (a file damaged or changed by hand)
    /// is a miss too: it is compiled again and replaced.
    pub fn lookup(&self, provider: &mut dyn SourceProvider) -> Option<Module> {
        let bytes = std::fs::read(self.file()).ok()?;
        let (questions, module) = parse(&bytes)?;
        let mut inputs = questions.iter().filter(|q| q.kind == Ask::Input);
        for (path, answer) in &self.inputs {
            let q = inputs.next()?;
            if &q.path != path || &q.answer != answer {
                return None;
            }
        }
        if inputs.next().is_some() {
            return None;
        }
        for q in questions.iter().filter(|q| q.kind != Ask::Input) {
            if ask_again(q, provider) != q.answer {
                return None;
            }
        }
        let module = Module::decode(module, puy_core::VERSION).ok()?;
        crate::cache::touch_dir(&self.dir);
        Some(module)
    }

    /// Stores `module` with what `recorder` recorded, in place of what the entry held: whether
    /// it was written. A failure to write is not reported: the program runs all the same, and is
    /// compiled again next time.
    pub fn store(&self, recorder: Recorder<'_>, module: &[u8]) -> bool {
        let inputs = self.inputs.iter().map(|(path, answer)| Question {
            kind: Ask::Input,
            path: path.clone(),
            answer: answer.clone(),
        });
        let questions: Vec<Question> = inputs.chain(recorder.questions).collect();
        let mut bytes = format!("{MAGIC}\n{}\n", questions.len()).into_bytes();
        for q in &questions {
            bytes.extend_from_slice(
                format!(
                    "{} {} {}\n",
                    q.kind.word(),
                    q.answer,
                    puy_host::hex(q.path.as_bytes())
                )
                .as_bytes(),
            );
        }
        bytes.extend_from_slice(module);
        if std::fs::create_dir_all(&self.dir).is_err() {
            return false;
        }
        // Written to a file of its own and renamed, so that a puy reading the entry at the same
        // time sees the old file or the new one, never a part
        let tmp = self
            .dir
            .join(format!("{FILE}.tmp{}", crate::temporary::process_number()));
        if std::fs::write(&tmp, &bytes).is_err() || std::fs::rename(&tmp, self.file()).is_err() {
            let _ = std::fs::remove_file(&tmp);
            return false;
        }
        crate::cache::touch_dir(&self.dir);
        true
    }
}

/// The record and the module of the file of an entry, or `None` when it is not one.
fn parse(bytes: &[u8]) -> Option<(Vec<Question>, &[u8])> {
    let mut rest = bytes;
    let mut line = || -> Option<&str> {
        let end = rest.iter().position(|&b| b == b'\n')?;
        let l = std::str::from_utf8(&rest[..end]).ok()?;
        rest = &rest[end + 1..];
        Some(l)
    };
    if line()? != MAGIC {
        return None;
    }
    let count: usize = line()?.parse().ok()?;
    let mut questions = Vec::with_capacity(count.min(1 << 16));
    for _ in 0..count {
        let mut parts = line()?.split(' ');
        let kind = Ask::from_word(parts.next()?)?;
        let answer = parts.next()?.to_string();
        let path = String::from_utf8(unhex(parts.next()?)?).ok()?;
        questions.push(Question { kind, path, answer });
    }
    Some((questions, rest))
}

/// The bytes of a text of hexadecimal digits.
fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use puy_core::source::MemorySourceProvider;

    /// The bytes of the module of a program that writes `text`.
    fn module_writing(text: &str) -> Vec<u8> {
        let source = format!("program P;\nbegin\n  WriteLn('{text}');\nend.\n");
        let out = puy_core::driver::compile(
            "p.pas",
            source.into_bytes(),
            &mut MemorySourceProvider::new(),
            &CompileOptions {
                extensions: crate::runtime::extensions(),
                ..CompileOptions::default()
            },
        );
        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
        out.module.expect("the program compiles")
    }

    /// The module of `bytes`.
    fn decoded(bytes: &[u8]) -> Module {
        Module::decode(bytes, puy_core::VERSION).expect("a module")
    }

    /// An empty directory of the test `name` in the system's temporary directory.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .join(format!("puy-compiled-{}", std::process::id()))
            .join(name);
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// An entry in a directory of its own under the system's temporary directory.
    fn entry(name: &str, inputs: &[(&str, &[u8])]) -> Entry {
        let dir = scratch(name);
        Entry {
            dir,
            inputs: inputs
                .iter()
                .map(|(p, b)| (p.to_string(), answer_hash(Ok(b))))
                .collect(),
        }
    }

    // A stored module is found while the provider answers the same, and not once a file it
    // read changes, a file it did not find appears, or the file passed changes.
    #[test]
    fn module_is_used_only_while_the_answers_are_the_same() {
        let mut files = MemorySourceProvider::new().with_file("a.pas", "unit A;");
        let e = entry("answers", &[("main.pas", b"program P;")]);
        let mut rec = Recorder::new(&mut files);
        rec.read("a.pas").unwrap();
        assert!(rec.read("b.pas").is_err());
        let module = module_writing("M");
        e.store(rec, &module);
        assert_eq!(e.lookup(&mut files), Some(decoded(&module)));
        let mut changed = MemorySourceProvider::new().with_file("a.pas", "unit A; ");
        assert_eq!(e.lookup(&mut changed), None);
        let mut appeared = files.clone().with_file("b.pas", "unit B;");
        assert_eq!(e.lookup(&mut appeared), None);
        let other = Entry {
            dir: e.dir.clone(),
            inputs: vec![("main.pas".into(), answer_hash(Ok(b"program Q;")))],
        };
        assert_eq!(other.lookup(&mut files), None);
    }

    // The record keeps paths with spaces and non-ASCII letters (they are written in hex).
    #[test]
    fn record_round_trips_any_path() {
        let mut files = MemorySourceProvider::new().with_file("dir x/ユニット.pas", "unit U;");
        let e = entry("paths", &[]);
        let mut rec = Recorder::new(&mut files);
        rec.read("dir x/ユニット.pas").unwrap();
        let module = module_writing("N");
        e.store(rec, &module);
        assert_eq!(e.lookup(&mut files), Some(decoded(&module)));
    }

    // Building the executable again (another size or time) changes the identity, even from
    // the same commit; a missing executable has none.
    #[test]
    fn identity_follows_the_executable() {
        let dir = scratch("identity");
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("puy");
        let set_time = |secs: u64| {
            std::fs::File::options()
                .write(true)
                .open(&exe)
                .unwrap()
                .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs))
                .unwrap();
        };
        std::fs::write(&exe, "1").unwrap();
        set_time(1_000);
        let first = identity_of(&exe).unwrap();
        assert!(first.ends_with(" 1 1000.000000000"), "{first}");
        assert_eq!(identity_of(&exe).as_deref(), Some(first.as_str()));
        set_time(2_000);
        assert_ne!(identity_of(&exe).as_deref(), Some(first.as_str()), "time");
        std::fs::write(&exe, "12").unwrap();
        set_time(1_000);
        assert_ne!(identity_of(&exe).as_deref(), Some(first.as_str()), "size");
        assert_eq!(identity_of(&dir.join("none")), None);
    }

    // A file that is not an entry's (another layout, cut short) is not used, nor a module that
    // does not decode after a record that matches.
    #[test]
    fn broken_file_is_not_used() {
        let mut files = MemorySourceProvider::new();
        let e = entry("broken", &[]);
        std::fs::create_dir_all(&e.dir).unwrap();
        for (idx, text) in [
            "puy-compiled 0\n0\nM",
            "puy-compiled 1\n2\nread 00 61\n",
            "",
            "puy-compiled 1\n0\nPUYC",
        ]
        .iter()
        .enumerate()
        {
            std::fs::write(e.file(), text).unwrap();
            assert_eq!(e.lookup(&mut files), None, "{idx}");
        }
        // A module cut short
        let module = module_writing("M");
        e.store(Recorder::new(&mut files), &module[..module.len() / 2]);
        assert_eq!(e.lookup(&mut files), None);
        e.store(Recorder::new(&mut files), &module);
        assert_eq!(e.lookup(&mut files), Some(decoded(&module)));
    }
}
