//! How a program that uses prebuilt extensions runs (`docs/spec/build.md` 6.11). On Windows and
//! macOS every runtime loads the libraries of its target. On Linux a runtime loads those of its own
//! libc only, and one linked statically loads none: the program gets the runtime for the libraries
//! its extensions have.

use puy_core::bytecode::Module;
use puy_core::diagnostics::{Code, Diagnostic, Severity, Stage};

#[cfg(not(target_os = "wasi"))]
use super::e2517;
use super::{Prebuilt, used};

/// How a runtime of Linux is linked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Linking {
    /// With musl, statically: it runs everywhere and loads no libraries
    Static,
    /// With musl, dynamically, started by the loader that goes with it
    Musl,
    /// With glibc, dynamically
    Gnu,
}

/// A libc of Linux, which the user can ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Libc {
    Musl,
    Gnu,
}

impl Libc {
    /// Its name in the names of the targets and in `linux-libc`.
    pub fn name(self) -> &'static str {
        match self {
            Libc::Musl => "musl",
            Libc::Gnu => "gnu",
        }
    }

    pub fn parse(name: &str) -> Option<Libc> {
        [Libc::Musl, Libc::Gnu]
            .into_iter()
            .find(|l| l.name() == name)
    }

    /// The runtime that loads its libraries.
    fn linking(self) -> Linking {
        match self {
            Libc::Musl => Linking::Musl,
            Libc::Gnu => Linking::Gnu,
        }
    }
}

/// A target of `puy build` without the libc its name may end with (`linux-x64-gnu` is `linux-x64`
/// with glibc).
pub fn split_target(target: &str) -> (&str, Option<Libc>) {
    if target.starts_with("linux-")
        && let Some((base, libc)) = target.rsplit_once('-')
        && let Some(libc) = Libc::parse(libc)
    {
        return (base, Some(libc));
    }
    (target, None)
}

/// The libc the user asked for, and where, for the messages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fixed {
    pub libc: Libc,
    pub by: String,
}

impl Linking {
    const ALL: [Linking; 3] = [Linking::Static, Linking::Musl, Linking::Gnu];

    /// How this puy is linked; `None` outside Linux.
    pub fn of_this_puy() -> Option<Linking> {
        let libc = puy_host::runtime_libc()?;
        Linking::ALL.into_iter().find(|l| l.described() == libc)
    }

    /// `libc` of the description of such a runtime (`docs/spec/build.md` 1.3).
    pub fn described(self) -> &'static str {
        match self {
            Linking::Static => "musl-static",
            Linking::Musl => "musl",
            Linking::Gnu => "gnu",
        }
    }

    /// The name of its toolchain for `target` (without a libc).
    pub fn toolchain(self, target: &str) -> String {
        match self {
            Linking::Static => target.to_string(),
            Linking::Musl => format!("{target}-musl"),
            Linking::Gnu => format!("{target}-gnu"),
        }
    }
}

/// The prebuilt extensions a program uses, and the runtime that loads them.
#[derive(Debug)]
#[cfg_attr(
    target_os = "wasi",
    expect(dead_code, reason = "WASI loads no libraries")
)]
pub struct Linked<'p> {
    /// How the runtime is linked on Linux; `None` elsewhere, where there is only one
    pub linking: Option<Linking>,
    pub used: Vec<&'p Prebuilt>,
}

fn e2515(message: String) -> Diagnostic {
    Diagnostic::new(Code::E(2515), Severity::Error, message, Stage::Driver)
}

/// [`linked_units`] of the program `module`.
pub fn linked<'p>(
    prebuilt: &'p [Prebuilt],
    module: &Module,
    target: Option<&str>,
    fixed: Option<&Fixed>,
) -> Result<Option<Linked<'p>>, Box<Diagnostic>> {
    let units: Vec<&str> = module.ext_units.iter().map(|u| u.name.as_str()).collect();
    linked_units(prebuilt, &units, target, fixed)
}

/// What a program that uses the extension units `units` needs to run on `target` (a target of
/// `puy build`, `None` for a computer that has no target name): `None` when it uses no prebuilt
/// extension. `fixed` is the libc the user asked for. The error is E2515 when no runtime of the
/// target can load the libraries.
pub fn linked_units<'p>(
    prebuilt: &'p [Prebuilt],
    units: &[&str],
    target: Option<&str>,
    fixed: Option<&Fixed>,
) -> Result<Option<Linked<'p>>, Box<Diagnostic>> {
    let used: Vec<&Prebuilt> = used(prebuilt, units).collect();
    let Some(first) = used.first() else {
        return Ok(None);
    };
    let name = &first.declared.name;
    let target = target.unwrap_or("this computer");
    if matches!(target, "web" | "web-standalone" | "wasi") {
        return Err(Box::new(
            e2515(format!(
                "the prebuilt extension `{name}` cannot be used on `{target}`"
            ))
            .with_note(
                "it is a shared library; an extension crate (`path`, `git` or `version` in \
                 `[extensions]`) is built into the runtime",
            ),
        ));
    }
    let (base, _) = split_target(target);
    if !base.starts_with("linux-") {
        require(&used, base)?;
        return Ok(Some(Linked {
            linking: None,
            used,
        }));
    }
    let linking = if crate::runtime::has_extension_crates() {
        custom_linking(fixed)?
    } else {
        choose(&used, base, fixed)?
    };
    if linking != Linking::Static {
        require(&used, &linking.toolchain(base)).map_err(|d| match fixed {
            Some(f) => Box::new(d.with_note(asked(f))),
            None => d,
        })?;
    }
    Ok(Some(Linked {
        linking: Some(linking),
        used,
    }))
}

fn asked(fixed: &Fixed) -> String {
    format!("{} asks for `{}`", fixed.by, fixed.libc.name())
}

/// The runtime to look for, for a program for `target` that needs `linked` and asks for `fixed`,
/// and whether it must be linked so: else the one next to `puy` does, however it is linked.
/// `None` outside Linux.
#[cfg(not(target_os = "wasi"))]
pub fn wanted(
    linked: Option<&Linked>,
    target: &str,
    fixed: Option<&Fixed>,
) -> Result<Option<(Linking, bool)>, Box<Diagnostic>> {
    if !target.starts_with("linux-") {
        return Ok(None);
    }
    if let Some(l) = linked {
        // The loader in the toolchain is not the one the custom runtime was linked for
        if l.linking == Some(Linking::Musl) && crate::runtime::has_extension_crates() {
            return Err(Box::new(
                e2515(
                    "cannot make an executable of the custom runtime of `[extensions]`: it needs \
                     the dynamic loader of musl of this system"
                        .to_string(),
                )
                .with_note(AS_CARGO_LINKS),
            ));
        }
        return Ok(l.linking.map(|linking| (linking, true)));
    }
    // Without libraries to load, musl is linked statically
    let linking = match fixed.map(|f| f.libc) {
        None => return Ok(Some((Linking::Static, false))),
        Some(Libc::Musl) => Linking::Static,
        Some(Libc::Gnu) => Linking::Gnu,
    };
    if crate::runtime::has_extension_crates() && Linking::of_this_puy() != Some(linking) {
        return Err(other_custom(fixed.expect("asked for")));
    }
    Ok(Some((linking, true)))
}

/// The error when the custom runtime of the project is not linked with the libc of `fixed`.
fn other_custom(fixed: &Fixed) -> Box<Diagnostic> {
    Box::new(
        e2515(format!(
            "the custom runtime of `[extensions]` is not linked with `{}`",
            fixed.libc.name()
        ))
        .with_note(AS_CARGO_LINKS)
        .with_note(asked(fixed)),
    )
}

const AS_CARGO_LINKS: &str = "the runtime with the extension crates of `[extensions]` is linked as \
                              Cargo links it for the default target of Rust";

/// The runtime of the custom puy with the extension crates of the project: the one Cargo built,
/// which is linked as this puy is.
fn custom_linking(fixed: Option<&Fixed>) -> Result<Linking, Box<Diagnostic>> {
    let own = Linking::of_this_puy().unwrap_or(Linking::Static);
    match fixed {
        _ if own == Linking::Static => Err(Box::new(
            e2515(
                "the custom runtime of `[extensions]` is linked statically, and loads no prebuilt \
                 extension"
                    .to_string(),
            )
            .with_note(AS_CARGO_LINKS),
        )),
        Some(f) if f.libc.linking() != own => Err(other_custom(f)),
        _ => Ok(own),
    }
}

/// The runtime of `target` (Linux, without a libc) for `used`: with musl when all of them have a
/// library for it, else with glibc.
fn choose(
    used: &[&Prebuilt],
    target: &str,
    fixed: Option<&Fixed>,
) -> Result<Linking, Box<Diagnostic>> {
    if let Some(f) = fixed {
        return Ok(f.libc.linking());
    }
    let has = |p: &Prebuilt, l: Linking| p.package.has_library(&l.toolchain(target));
    for linking in [Linking::Musl, Linking::Gnu] {
        if used.iter().all(|p| has(p, linking)) {
            return Ok(linking);
        }
    }
    if let Some(p) = used
        .iter()
        .find(|p| !has(p, Linking::Musl) && !has(p, Linking::Gnu))
    {
        return Err(no_library(p, target));
    }
    let mut d = e2515(format!(
        "no runtime of `{target}` loads every prebuilt extension of the program: some have a \
         library for musl only, and some for glibc only"
    ));
    for p in used {
        d = d.with_note(format!("`{}` has {}", p.declared.name, libraries_of(p)));
    }
    Err(Box::new(d))
}

/// The error when one of `used` has no library for `target`.
fn require(used: &[&Prebuilt], target: &str) -> Result<(), Box<Diagnostic>> {
    match used.iter().find(|p| !p.package.has_library(target)) {
        Some(p) => Err(no_library(p, target)),
        None => Ok(()),
    }
}

fn no_library(p: &Prebuilt, target: &str) -> Box<Diagnostic> {
    Box::new(
        e2515(format!(
            "the extension `{}` has no library for `{target}`",
            p.declared.name
        ))
        .with_note(format!("it has {}", libraries_of(p))),
    )
}

fn libraries_of(p: &Prebuilt) -> String {
    let targets: Vec<String> = p.package.targets().map(|t| format!("`{t}`")).collect();
    format!("libraries for {}", targets.join(", "))
}

/// The library of a prebuilt extension for one target, read from its package.
#[cfg_attr(target_os = "wasi", allow(dead_code))]
pub struct LibraryFile {
    /// The name of the extension
    pub name: String,
    pub glibc: Option<(u16, u16)>,
    pub bytes: Vec<u8>,
}

#[cfg(not(target_os = "wasi"))]
impl Linked<'_> {
    /// The libraries for `target` (without a libc), from the packages, which are read again: only
    /// a program that uses them needs them.
    pub fn libraries(&self, target: &str) -> Result<Vec<LibraryFile>, Box<Diagnostic>> {
        let target = match self.linking {
            Some(linking) => linking.toolchain(target),
            None => target.to_string(),
        };
        self.used
            .iter()
            .map(|p| {
                let (package, mut files, sha256) =
                    super::read(std::path::Path::new(&p.shown), &p.shown).map_err(e2517)?;
                // What was compiled with is what runs
                if sha256 != p.sha256 || package != p.package {
                    return Err(Box::new(e2517(format!(
                        "the extension `{}` changed while the program was compiled",
                        p.shown
                    ))));
                }
                let library = package.libraries.iter().find(|l| l.target == target);
                let library = library.expect("the target was chosen by the libraries");
                Ok(LibraryFile {
                    name: p.declared.name.clone(),
                    glibc: library.glibc,
                    bytes: files
                        .remove(&library.file)
                        .expect("checked with the package"),
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{PrebuiltExtension, Version};

    /// The prebuilt extension `name` with libraries for `targets`.
    fn extension(name: &str, targets: &[&str]) -> Prebuilt {
        let (package, _) = super::super::tests::package(targets);
        Prebuilt {
            declared: PrebuiltExtension {
                name: name.to_string(),
                path: String::new(),
                span: puy_core::source::Span::new(
                    puy_core::source::FileId(0),
                    puy_core::source::TextRange::empty(0.into()),
                ),
            },
            shown: name.to_string(),
            package: crate::prebuilt::Package {
                version: Version::parse("1.0.0").expect("a version"),
                ..package
            },
            sha256: None,
            units: Vec::new(),
        }
    }

    /// The runtime for extensions with libraries for each of `libraries`, or the message.
    fn chosen(libraries: &[&[&str]], libc: Option<Libc>) -> Result<Linking, String> {
        let all: Vec<Prebuilt> = libraries
            .iter()
            .enumerate()
            .map(|(i, targets)| extension(&format!("e{i}"), targets))
            .collect();
        let fixed = libc.map(|libc| Fixed {
            libc,
            by: "the test".to_string(),
        });
        let used: Vec<&Prebuilt> = all.iter().collect();
        choose(&used, "linux-x64", fixed.as_ref()).map_err(|d| d.message)
    }

    // The table of `docs/spec/build.md` 6.11: musl when every extension has a library for it, else
    // glibc when every one has one for that, unless the libc was asked for.
    #[test]
    fn runtime_by_the_libraries() {
        const MUSL: &str = "linux-x64-musl";
        const GNU: &str = "linux-x64-gnu";
        assert_eq!(chosen(&[&[MUSL, GNU], &[MUSL]], None), Ok(Linking::Musl));
        assert_eq!(chosen(&[&[MUSL, GNU], &[GNU]], None), Ok(Linking::Gnu));
        assert_eq!(chosen(&[&[MUSL, GNU]], Some(Libc::Gnu)), Ok(Linking::Gnu));
        assert_eq!(
            chosen(&[&[MUSL], &[GNU]], None),
            Err(
                "no runtime of `linux-x64` loads every prebuilt extension of the program: some \
                 have a library for musl only, and some for glibc only"
                    .to_string()
            )
        );
        assert_eq!(
            chosen(&[&[MUSL], &["linux-arm64-gnu"]], None),
            Err("the extension `e1` has no library for `linux-x64`".to_string())
        );
    }

    // Only the targets of Linux have a libc in their names.
    #[test]
    fn libc_of_a_target() {
        for (target, base, libc) in [
            ("linux-x64", "linux-x64", None),
            ("linux-x64-musl", "linux-x64", Some(Libc::Musl)),
            ("linux-arm64-gnu", "linux-arm64", Some(Libc::Gnu)),
            ("web-standalone", "web-standalone", None),
            ("windows-x64", "windows-x64", None),
        ] {
            assert_eq!(split_target(target), (base, libc), "{target}");
        }
    }
}
