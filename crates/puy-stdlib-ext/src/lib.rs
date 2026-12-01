//! The Rust parts of the Puy standard library (`docs/design/stdlib.md` 3.1, 3.3): the units that
//! the Pascal units of `puy-stdlib` use for what is written in Rust, each an extension written
//! with `puy-ext` (requirements §4.6, §6).
//!
//! The units live one per file in `src/units/` (the Rust parts of `System.SysUtils` in
//! `system_sysutils.rs`); `build.rs` declares their modules and the table [`EXTENSIONS`]. Every
//! runtime registers all of them ([`extensions`]; `docs/design/extensions.md` 3.12), so that a
//! module runs on every target. Like `puy-core`, this crate does no I/O: what needs the OS goes
//! through the isolate's `HostSet`.

include!(concat!(env!("OUT_DIR"), "/units.rs"));

/// The standard library's extensions, for the compiler and the isolate alike.
pub fn extensions() -> puy_ext::ExtensionSet {
    let mut set = puy_ext::ExtensionSet::new();
    for ext in EXTENSIONS {
        set.add_internal(ext);
    }
    set
}

// The bundled SQLite and its compile-time options (docs/design/data.md 6.1). Puy.Data.Sqlite
// (M5-198) is not written yet, so these only check that the crate builds and links on every
// native target with the options of `.cargo/config.toml`. Only puy-runtime-native enables the
// `sqlite` feature, so they run under `cargo test --workspace` (feature unification) or with
// `cargo test -p puy-stdlib-ext --features sqlite`; plain `cargo test -p puy-stdlib-ext` skips them.
#[cfg(all(test, feature = "sqlite"))]
mod sqlite_tests {
    fn compile_options() -> Vec<String> {
        let db = rusqlite::Connection::open_in_memory().expect("an in-memory database opens");
        let mut stmt = db
            .prepare("PRAGMA compile_options")
            .expect("the pragma is valid SQL");
        stmt.query_map([], |row| row.get(0))
            .expect("the pragma runs")
            .collect::<Result<_, _>>()
            .expect("every option is text")
    }

    // The bundled SQLite runs a query; its version is the one data.md 6.1 chose.
    #[test]
    fn bundled_sqlite_runs() {
        let db = rusqlite::Connection::open_in_memory().expect("an in-memory database opens");
        let version: String = db
            .query_row("select sqlite_version()", [], |row| row.get(0))
            .expect("the query runs");
        assert_eq!(version, "3.54.1");
    }

    // LIBSQLITE3_FLAGS in .cargo/config.toml takes loading extensions out, so a statically
    // linked binary has no way to load a shared library.
    #[test]
    fn load_extension_is_omitted() {
        let options = compile_options();
        assert!(
            options.iter().any(|o| o == "OMIT_LOAD_EXTENSION"),
            "{options:?}"
        );
        assert!(
            !options
                .iter()
                .any(|o| o.starts_with("ENABLE_LOAD_EXTENSION")),
            "{options:?}"
        );
    }

    // The other defaults of libsqlite3-sys's `bundled` stay on (data.md 6.1).
    #[test]
    fn bundled_defaults_are_kept() {
        let options = compile_options();
        for want in [
            "ENABLE_FTS3",
            "ENABLE_FTS5",
            "ENABLE_RTREE",
            "ENABLE_STAT4",
            "ENABLE_DBSTAT_VTAB",
            "ENABLE_COLUMN_METADATA",
            "DEFAULT_FOREIGN_KEYS",
            "SOUNDEX",
            "USE_URI",
        ] {
            assert!(options.iter().any(|o| o == want), "{want}: {options:?}");
        }
    }
}
