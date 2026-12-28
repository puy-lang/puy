//! Argument parsing (`docs/spec/diagnostics.md` 10.1, 10.6; requirements §9.3).
//!
//! For `run`, shebang, and `-e`, `puy`'s own options go before the file, `-`, or `-e`; everything
//! after that is program arguments.
//! For `check` / `fix` / `explain`, options may also follow the operands.
//!
//! The commands and the options are one table ([`COMMANDS`], [`OPTIONS`]): the help of `puy`, the
//! help of each command and the check that an option belongs to the command all come from it.

use std::ffi::OsString;

use crate::manifest::ExecutableSource;

/// A command of `puy`, or a command of a command (`i18n extract`).
pub struct CommandSpec {
    /// The name: one word, or two for a command of `i18n`, `cache`, `toolchain` or `extensions`
    pub name: &'static str,
    /// What follows the name in the usage line of its help
    pub operands: &'static str,
    /// The line in the list of commands
    pub summary: &'static str,
    /// The description in its help (one or two lines)
    pub about: &'static str,
}

const fn command(
    name: &'static str,
    operands: &'static str,
    summary: &'static str,
    about: &'static str,
) -> CommandSpec {
    CommandSpec {
        name,
        operands,
        summary,
        about,
    }
}

/// The commands, in the order of the help.
pub const COMMANDS: &[CommandSpec] = &[
    command(
        "run",
        "[options] <file|-> [args...]",
        "Compile and run a program",
        "Compile and run a program (`-` reads the source from stdin).\n\
         The arguments after the file go to the program, `--help` among them.",
    ),
    command(
        "build",
        "[options] [name|file]",
        "Build programs into executables",
        "Build the programs of `bin/` (or the one named, or a file) into executables.",
    ),
    command(
        "check",
        "[options] <file|->",
        "Type-check a file without running it",
        "Type-check a file without running it (`-` reads the source from stdin).",
    ),
    command(
        "fix",
        "[options] <file>",
        "Apply the safe fixes to a file",
        "Apply the safe fixes of the diagnostics to the file.",
    ),
    command(
        "fmt",
        "[options] [paths...]",
        "Format the sources",
        "Format the sources of the package (or the files and folders given; `-` formats stdin to\n\
         stdout).",
    ),
    command(
        "test",
        "[options] [paths...]",
        "Run the tests",
        "Run the tests of the package and the examples in its documentation comments and in the\n\
         Markdown files `[test]` of `puy.toml` names (or those of the files and folders given).",
    ),
    command(
        "bench",
        "[options] [paths...]",
        "Run the benchmarks",
        "Run the benchmarks of the package (or of the test files and folders given) in a release\n\
         build.",
    ),
    command(
        "serve",
        "[options] [directory]",
        "Serve a directory over HTTP or HTTPS",
        "Serve a directory over HTTP or HTTPS (default: the current directory).",
    ),
    command(
        "i18n",
        "<command> [options]",
        "Extract and check the texts to translate",
        "Extract the texts to translate, and make, update and check the translations.",
    ),
    command(
        "i18n extract",
        "[options] [files...]",
        "Write the texts to translate to a template",
        "Write the texts to translate of the programs to a template (`locales/messages.pot`).\n\
         Without files, the programs of `bin/` and the units of `src/` of the package.",
    ),
    command(
        "i18n update",
        "[options] [files...]",
        "Extract and merge the template into each translation",
        "Extract the texts to translate and merge the template into each translation\n\
         (`locales/*.po`). Without files, the programs of `bin/` and the units of `src/` of the\n\
         package.",
    ),
    command(
        "i18n init",
        "[options] <language>",
        "Make a translation from the template",
        "Make a translation (`locales/<language>.po`) from the template.",
    ),
    command(
        "i18n check",
        "[options] [files...]",
        "Check the translations against the template",
        "Check the translations against the template.",
    ),
    command(
        "sync",
        "[options]",
        "Resolve the dependencies, write `puy.lock` and fetch them",
        "Resolve the dependencies, write `puy.lock` and fetch them.",
    ),
    command(
        "lock",
        "[options] [<script> | --upgrade [names...]]",
        "Resolve the dependencies and write the lock file only",
        "Resolve the dependencies and write `puy.lock` only.\n\
         With a script, resolve the dependencies of its inline metadata into `<script>.lock`.",
    ),
    command(
        "add",
        "[options] <name>[@<range>]",
        "Add a dependency",
        "Add a dependency to `puy.toml`, resolve and fetch it.",
    ),
    command(
        "remove",
        "[options] <name>",
        "Remove a dependency",
        "Remove a dependency from `puy.toml` and resolve again.",
    ),
    command(
        "task",
        "[options] [name] [-- args...]",
        "Run a task of `[tasks]`",
        "Run a task of `[tasks]` with the arguments after `--` (without a name, list the tasks).",
    ),
    command(
        "init",
        "[options] [directory]",
        "Make a package",
        "Make a package in the directory (default: the current directory).",
    ),
    command(
        "publish",
        "--to <repository> [options]",
        "Write the package to a local repository",
        "Write the package to a local repository, or mark a published version as yanked.",
    ),
    command(
        "cache",
        "<command> [options]",
        "Clean up the cache or show its size",
        "Remove what is in the cache, or show its size.",
    ),
    command(
        "cache clean",
        "[options]",
        "Remove everything in the cache",
        "Remove everything in the cache.",
    ),
    command(
        "cache prune",
        "[options]",
        "Remove what has not been used for a while",
        "Remove what has not been used for a while from the cache.",
    ),
    command(
        "cache info",
        "[options]",
        "Show the size of each kind",
        "Show the size of each kind of thing in the cache.",
    ),
    command(
        "toolchain",
        "<command> [options]",
        "Install, list or remove the versions of puy and the runtimes",
        "Install other versions of puy and the runtimes of the targets of `puy build`, or list or \
         remove those installed.",
    ),
    command(
        "toolchain install",
        "[version|latest] [--target <target|all>] [options]",
        "Fetch a version of puy, or the runtime of a target",
        "Fetch a version of puy, or with `--target` the runtime of a target (of this version \
         without one), into the toolchains of `PUY_HOME`.",
    ),
    command(
        "toolchain list",
        "[options]",
        "List the versions and the runtimes installed",
        "List the versions in the toolchains of `PUY_HOME`, with their `puy` and runtimes, and \
         show the version the working directory is for. Nothing is fetched.",
    ),
    command(
        "toolchain remove",
        "<version>... [options]",
        "Remove versions",
        "Remove versions, with their runtimes, from the toolchains of `PUY_HOME`. The version of \
         this puy stays.",
    ),
    command(
        "toolchain prune",
        "[options]",
        "Remove the versions that have not been used for a while",
        "Remove the versions that have not been used for a while, with their runtimes, from the \
         toolchains of `PUY_HOME`. The version of this puy stays.",
    ),
    command(
        "licenses",
        "[file] [options]",
        "List the licenses of the package and its dependencies",
        "List the licenses of the package and its dependencies, or write the notices to distribute \
         with the outputs of `puy build` (`--with-text --include-toolchain`).",
    ),
    command(
        "extensions",
        "[options]",
        "List the extension units of this puy",
        "List the extension units of this puy (with `[extensions]`, of the custom puy), and those\n\
         of the prebuilt extensions of the package.",
    ),
    command(
        "extensions pack",
        "[options] <library|package>...",
        "Make the package of a prebuilt extension",
        "Make the package (`.puyext`) of a prebuilt extension from a shared library built for this\n\
         computer, or join packages made for other targets into one.",
    ),
    command(
        "doc",
        "[options] <name>",
        "Show the documentation of a unit or a declaration",
        "Show the declarations and the documentation comments of a unit (`System.Classes`), a type,\n\
         a routine or a member (`TStringList`, `Acme.Json.TReader.Next`): of the standard library,\n\
         the package, its direct dependencies and the extensions.",
    ),
    command(
        "api-dump",
        "[options]",
        "Write the declarations of the package as Markdown",
        "Write the declarations and the documentation comments of every unit of the package as one\n\
         Markdown document.",
    ),
    command(
        "explain",
        "<code>",
        "Explain an error code",
        "Explain an error code.",
    ),
];

/// The commands planned for later releases: known, but not available.
const UNAVAILABLE: &[&str] = &[];

/// Which commands an option belongs to.
#[derive(Clone, Copy)]
pub enum Scope {
    /// Every command (and none)
    Common,
    /// Only without a command (`--version`)
    Alone,
    /// The commands named (a command of `i18n`, `cache`, `toolchain` or `extensions` with its two
    /// words)
    Only(&'static [&'static str]),
}

/// An option of `puy`. One option may have a row for each command with a help of its own
/// (`--output`).
pub struct OptionSpec {
    pub long: &'static str,
    pub short: Option<&'static str>,
    /// The form of the value (empty for a flag)
    pub value: &'static str,
    pub help: &'static str,
    pub scope: Scope,
}

const fn opt(
    long: &'static str,
    value: &'static str,
    help: &'static str,
    scope: Scope,
) -> OptionSpec {
    OptionSpec {
        long,
        short: None,
        value,
        help,
        scope,
    }
}

const fn short(s: &'static str, o: OptionSpec) -> OptionSpec {
    OptionSpec {
        short: Some(s),
        ..o
    }
}

const COMPILE: &[&str] = &["run", "check", "fix", "test", "bench", "build"];
const BUILD: &[&str] = &["build"];
const TEST: &[&str] = &["test"];
const BENCH: &[&str] = &["bench"];
const PROFILE: &[&str] = &["run", "test", "bench"];
const SERVE: &[&str] = &["serve"];
const ADD: &[&str] = &["add"];
const INIT: &[&str] = &["init"];
const PUBLISH: &[&str] = &["publish"];
const PACK: &[&str] = &["extensions pack"];

/// The options, in the order of the help.
pub const OPTIONS: &[OptionSpec] = &[
    opt(
        "--format",
        "text|json",
        "Output format for diagnostics and reports (default: text)",
        Scope::Common,
    ),
    opt(
        "--color",
        "auto|always|never",
        "When to color the diagnostics (default: auto)",
        Scope::Common,
    ),
    opt(
        "--define",
        "NAME",
        "Define a conditional symbol (repeatable)",
        Scope::Common,
    ),
    opt(
        "--stdout-buffering",
        "auto|line|full|none",
        "How the program's stdout is buffered",
        Scope::Common,
    ),
    opt(
        "--log-level",
        "LEVELS",
        "Lowest level of the log (`info`, or `warn,server=debug`)",
        Scope::Common,
    ),
    opt(
        "--log-format",
        "text|json",
        "Form of the records of the log (default: text, json with --format json)",
        Scope::Common,
    ),
    opt(
        "--log-output",
        "OUTPUT",
        "Where the log goes: stderr (default), stdout or a file to append to",
        Scope::Common,
    ),
    opt(
        "--runtime-info",
        "startup|exit|both",
        "Write the runtime information at startup, at exit or both",
        Scope::Only(&["run"]),
    ),
    opt(
        "--variable-dump",
        "",
        "Show the variables of each frame when an exception is not caught",
        Scope::Only(&["run", "test"]),
    ),
    opt(
        "--profile",
        "",
        "Report the time and the calls of each function, and the waits, at the end",
        Scope::Only(PROFILE),
    ),
    opt(
        "--profile-out",
        "FILE",
        "With --profile: write the call stacks for a flame graph to FILE",
        Scope::Only(PROFILE),
    ),
    opt(
        "--profile-waits-out",
        "FILE",
        "With --profile: write the call stacks of the waits to FILE",
        Scope::Only(PROFILE),
    ),
    opt(
        "--trace",
        "",
        "Write the calls, the tasks and the units as they run (=NAME: of a unit or function, repeatable)",
        Scope::Only(PROFILE),
    ),
    opt(
        "--trace-events",
        "KINDS",
        "With --trace: only these of calls, tasks, init and template (separated by commas)",
        Scope::Only(PROFILE),
    ),
    opt(
        "--trace-format",
        "text|json",
        "With --trace or --trace-refs: form of the records (default: text, json with --format json)",
        Scope::Only(PROFILE),
    ),
    opt(
        "--trace-limit",
        "N",
        "With --trace or --trace-refs: stop after N records (default: 100000; 0: no limit)",
        Scope::Only(PROFILE),
    ),
    opt(
        "--trace-out",
        "FILE",
        "With --trace or --trace-refs: write to FILE instead of standard error",
        Scope::Only(PROFILE),
    ),
    opt(
        "--trace-refs",
        "CLASS",
        "Write how the reference counts of the instances of CLASS change (repeatable; *: any text)",
        Scope::Only(PROFILE),
    ),
    opt(
        "--trace-values",
        "",
        "With --trace: write the arguments and the results of the calls too",
        Scope::Only(PROFILE),
    ),
    opt(
        "--dump",
        "tokens|cst|hir|ir|bytecode",
        "Print a stage of the compiler",
        Scope::Only(&["check"]),
    ),
    opt(
        "--keep-line-endings",
        "",
        "Keep the file's line endings",
        Scope::Only(&["fix"]),
    ),
    opt(
        "--debug",
        "",
        "A debug build (default: release)",
        Scope::Only(&["build", "bench"]),
    ),
    opt(
        "--variable-dump",
        "",
        "With --debug: let `PUY_VARIABLE_DUMP=1` and `PUY_TRACE_VALUES=1` show the variables",
        Scope::Only(BUILD),
    ),
    opt(
        "--emit",
        "bytecode",
        "Write the bytecode (`.puyc`) instead of an executable",
        Scope::Only(BUILD),
    ),
    opt(
        "--target",
        "TARGET",
        "The target of the executable (default: this computer's)",
        Scope::Only(BUILD),
    ),
    opt(
        "--target",
        "TARGET|all",
        "The target whose runtime to install (`all`: every target)",
        Scope::Only(&["toolchain install"]),
    ),
    opt(
        "--compress",
        "",
        "Compress the executable, which unpacks itself when it starts",
        Scope::Only(BUILD),
    ),
    short(
        "-o",
        opt(
            "--output",
            "FILE",
            "The file to write (one program only)",
            Scope::Only(BUILD),
        ),
    ),
    opt(
        "--icon",
        "FILE",
        "The icon of a Windows executable (PNG or ICO)",
        Scope::Only(BUILD),
    ),
    opt(
        "--product-name",
        "TEXT",
        "The product name of a Windows executable",
        Scope::Only(BUILD),
    ),
    opt(
        "--company",
        "TEXT",
        "The company of a Windows executable",
        Scope::Only(BUILD),
    ),
    opt(
        "--copyright",
        "TEXT",
        "The copyright of a Windows executable",
        Scope::Only(BUILD),
    ),
    opt(
        "--dpi-aware",
        "true|false",
        "Whether a Windows executable is DPI aware",
        Scope::Only(BUILD),
    ),
    opt(
        "--require-admin",
        "true|false",
        "Whether a Windows executable runs as administrator",
        Scope::Only(BUILD),
    ),
    opt(
        "--separate-extensions",
        "true|false",
        "Whether the libraries of prebuilt extensions go next to the executable, not into it",
        Scope::Only(BUILD),
    ),
    opt(
        "--subsystem",
        "console",
        "The subsystem of a Windows executable (`gui` is planned for M8)",
        Scope::Only(BUILD),
    ),
    opt(
        "--check",
        "",
        "Write nothing; show what would change and fail if anything would",
        Scope::Only(&["fmt"]),
    ),
    opt(
        "--stdin-path",
        "PATH",
        "With `-`: the path of the source read from stdin (for `puy.toml` and `[fmt]`)",
        Scope::Only(&["fmt"]),
    ),
    opt(
        "--filter",
        "TEXT",
        "Run the tests whose names contain TEXT (repeatable)",
        Scope::Only(TEST),
    ),
    opt(
        "--filter",
        "TEXT",
        "Run the benchmarks whose names contain TEXT (repeatable)",
        Scope::Only(BENCH),
    ),
    opt(
        "--exact",
        "",
        "`--filter` matches whole names",
        Scope::Only(&["test", "bench"]),
    ),
    opt(
        "--bench-time",
        "SECONDS",
        "How long each measurement of a benchmark runs (default 1)",
        Scope::Only(BENCH),
    ),
    opt(
        "--count",
        "N",
        "How many times each benchmark is measured (default 5)",
        Scope::Only(BENCH),
    ),
    opt(
        "--compare",
        "FILE",
        "Compare with the results of `puy bench --format json` saved in FILE",
        Scope::Only(BENCH),
    ),
    opt(
        "--seed",
        "N",
        "The seed of the run (an Int64)",
        Scope::Only(TEST),
    ),
    opt(
        "--timeout",
        "SECONDS",
        "Time limit of each test (default 60; 0 for none)",
        Scope::Only(TEST),
    ),
    short(
        "-j",
        opt(
            "--jobs",
            "N",
            "Number of test workers (default: available parallelism)",
            Scope::Only(TEST),
        ),
    ),
    opt(
        "--shuffle",
        "",
        "Shuffle execution order using the run seed",
        Scope::Only(TEST),
    ),
    opt(
        "--show-output",
        "",
        "Print the output of every test",
        Scope::Only(TEST),
    ),
    opt(
        "--junit",
        "FILE",
        "Write a JUnit XML report to FILE",
        Scope::Only(TEST),
    ),
    opt(
        "--coverage",
        "",
        "Report which lines of the package's units the tests ran",
        Scope::Only(TEST),
    ),
    opt(
        "--coverage-lcov",
        "FILE",
        "Write the coverage to FILE in the LCOV format too (implies --coverage)",
        Scope::Only(TEST),
    ),
    opt(
        "--update",
        "",
        "Write the snapshots that differ or are missing",
        Scope::Only(TEST),
    ),
    opt(
        "--port",
        "N",
        "The port to listen on (default 8000; 0 lets the OS choose)",
        Scope::Only(SERVE),
    ),
    opt(
        "--bind",
        "ADDRESS",
        "The IP address to bind (default 127.0.0.1; 0.0.0.0 or :: for all)",
        Scope::Only(SERVE),
    ),
    opt(
        "--no-listing",
        "",
        "Answer 404 for a directory without index.html",
        Scope::Only(SERVE),
    ),
    opt(
        "--serve-index-for-missing",
        "",
        "Answer index.html for a missing path without an extension",
        Scope::Only(SERVE),
    ),
    opt(
        "--tls-cert",
        "FILE",
        "Serve HTTPS with the certificate chain in FILE (PEM)",
        Scope::Only(SERVE),
    ),
    opt(
        "--tls-key",
        "FILE",
        "The private key of `--tls-cert` (PEM)",
        Scope::Only(SERVE),
    ),
    short(
        "-o",
        opt(
            "--output",
            "FILE",
            "The template to write (default locales/messages.pot)",
            Scope::Only(&["i18n extract"]),
        ),
    ),
    opt(
        "--dir",
        "DIRECTORY",
        "The translations (default locales)",
        Scope::Only(&["i18n update", "i18n init", "i18n check"]),
    ),
    opt(
        "--upgrade",
        "",
        "Choose the newest versions again (of the packages named, or all)",
        Scope::Only(&["lock"]),
    ),
    opt(
        "--path",
        "PATH",
        "A path dependency (the directory of its `puy.toml`)",
        Scope::Only(ADD),
    ),
    opt(
        "--source",
        "NAME",
        "A dependency from the source NAME of `[sources]`",
        Scope::Only(ADD),
    ),
    opt(
        "--git",
        "URL",
        "A dependency from a Git repository",
        Scope::Only(ADD),
    ),
    opt(
        "--tag",
        "TAG",
        "With `--git`: the tag to take",
        Scope::Only(ADD),
    ),
    opt(
        "--rev",
        "REVISION",
        "With `--git`: the commit to take",
        Scope::Only(ADD),
    ),
    opt(
        "--branch",
        "BRANCH",
        "With `--git`: the branch to take",
        Scope::Only(ADD),
    ),
    opt(
        "--member",
        "FOLDER",
        "The member of the workspace whose `puy.toml` to change",
        Scope::Only(&["add", "remove"]),
    ),
    opt(
        "--name",
        "NAME",
        "The package name (default: from the directory name)",
        Scope::Only(INIT),
    ),
    opt(
        "--template",
        "NAME",
        "cli (default), lib or web",
        Scope::Only(INIT),
    ),
    opt(
        "--from",
        "FILE",
        "Make the package from a script and its inline metadata",
        Scope::Only(INIT),
    ),
    opt(
        "--to",
        "SOURCE",
        "The local repository (a name in `[sources]` or a directory)",
        Scope::Only(PUBLISH),
    ),
    opt(
        "--dry-run",
        "",
        "List the files of the archive and write nothing",
        Scope::Only(PUBLISH),
    ),
    opt(
        "--yank",
        "VERSION",
        "Mark a published version as yanked",
        Scope::Only(PUBLISH),
    ),
    opt("--unyank", "VERSION", "Undo `--yank`", Scope::Only(PUBLISH)),
    opt(
        "--with-text",
        "",
        "Write the license files of the packages instead of the list",
        Scope::Only(&["licenses"]),
    ),
    opt(
        "--include-toolchain",
        "",
        "Add Puy and the third-party software in the runtime of the outputs of `puy build`",
        Scope::Only(&["licenses"]),
    ),
    opt(
        "--target",
        "TARGET",
        "With `--include-toolchain`: the target of `puy build` (default: this computer's)",
        Scope::Only(&["licenses"]),
    ),
    opt(
        "--max-age",
        "DAYS",
        "Remove what has not been used for DAYS days (default: `cache.max-age`, else 90)",
        Scope::Only(&["cache prune"]),
    ),
    opt(
        "--max-age",
        "DAYS",
        "Remove the versions that have not been used for DAYS days (default: 90)",
        Scope::Only(&["toolchain prune"]),
    ),
    opt(
        "--locked",
        "",
        "Fail instead of changing the lock file",
        Scope::Only(&[
            "run",
            "check",
            "fix",
            "test",
            "bench",
            "build",
            "sync",
            "lock",
            "licenses",
            "extensions",
            "doc",
        ]),
    ),
    opt(
        "--offline",
        "",
        "Use only the cache, never the network, for the dependencies (also `PUY_OFFLINE=1`)",
        Scope::Only(&[
            "run",
            "check",
            "fix",
            "test",
            "bench",
            "build",
            "sync",
            "lock",
            "add",
            "remove",
            "licenses",
            "extensions",
            "doc",
        ]),
    ),
    opt(
        "--offline",
        "",
        "Never use the network to fetch (also `PUY_OFFLINE=1`)",
        Scope::Only(&["toolchain install"]),
    ),
    opt(
        "--dependency-warnings",
        "",
        "Show the warnings of the dependency packages",
        Scope::Only(COMPILE),
    ),
    opt(
        "--no-cache",
        "",
        "Compile even when the cache holds the module, and keep nothing",
        Scope::Only(&["run", "test", "bench"]),
    ),
    opt(
        "--rebuild-extensions",
        "",
        "Build the custom puy of `[extensions]` with Cargo even when it is up to date",
        Scope::Only(&[
            "run",
            "check",
            "fix",
            "test",
            "bench",
            "build",
            "extensions",
            "doc",
        ]),
    ),
    opt(
        "--name",
        "NAME",
        "The name of the extension (needed for a library)",
        Scope::Only(PACK),
    ),
    opt(
        "--version",
        "VERSION",
        "The version of the extension (needed for a library)",
        Scope::Only(PACK),
    ),
    opt(
        "--units",
        "DIR",
        "The folder of the declarations a library does not carry (one written in C)",
        Scope::Only(PACK),
    ),
    short(
        "-o",
        opt(
            "--output",
            "FILE",
            "The package to write (default: `<name>-<version>.puyext`)",
            Scope::Only(PACK),
        ),
    ),
    short(
        "-V",
        opt("--version", "", "Print the version", Scope::Alone),
    ),
    short("-h", opt("--help", "", "Print the help", Scope::Common)),
];

/// The width of the first column of the help.
const COLUMN: usize = 26;

fn command_spec(name: &str) -> Option<&'static CommandSpec> {
    COMMANDS.iter().find(|c| c.name == name)
}

/// Whether `name` is a command of `puy` (of one word).
#[cfg(not(target_os = "wasi"))]
pub fn is_command(name: &str) -> bool {
    command_spec(name).is_some_and(|c| !c.name.contains(' '))
}

/// The commands of a command with commands (`i18n`, `cache`, `toolchain`, `extensions`).
fn subcommands(family: &str) -> impl Iterator<Item = &'static CommandSpec> + '_ {
    COMMANDS.iter().filter(move |c| {
        c.name
            .strip_prefix(family)
            .is_some_and(|rest| rest.starts_with(' '))
    })
}

/// The option of the table spelled `arg` (its long or short name; `--runtime-info=WHEN` too).
fn option_spec(arg: &str) -> Option<&'static OptionSpec> {
    let long = arg.split_once('=').map_or(arg, |(name, _)| name);
    OPTIONS
        .iter()
        .find(|o| o.long == long || o.short == Some(arg))
}

/// Whether the option belongs to `command` (a command of `i18n`, `cache`, `toolchain` or
/// `extensions` with its two words; a command with commands takes the options of each of them).
fn belongs(o: &OptionSpec, command: &str) -> bool {
    match o.scope {
        Scope::Common => true,
        Scope::Alone => false,
        Scope::Only(names) => names.iter().any(|n| {
            *n == command
                || n.strip_prefix(command)
                    .is_some_and(|rest| rest.starts_with(' '))
        }),
    }
}

/// Refuses the first option of `given` (long names) that does not belong to `command`. For a
/// command of `i18n` or `cache`, the message names the commands of the same family only.
fn check_options(given: &[&str], command: &str) -> Result<(), String> {
    check_options_with(given, command, |o| belongs(o, command))
}

/// [`check_options`] with what belongs to the command.
fn check_options_with(
    given: &[&str],
    command: &str,
    belongs: impl Fn(&OptionSpec) -> bool,
) -> Result<(), String> {
    for long in given {
        let rows = OPTIONS.iter().filter(|o| o.long == *long);
        if rows.clone().any(&belongs) {
            continue;
        }
        // Outside a command, `--version` is that of puy
        if rows.clone().any(|o| matches!(o.scope, Scope::Alone)) {
            return Err(format!("`{long}` cannot be used with a command"));
        }
        let family = command.split_once(' ').map(|(f, _)| f);
        let mut owners: Vec<&str> = Vec::new();
        for o in rows {
            if let Scope::Only(names) = o.scope {
                for n in names {
                    let same_family = family.is_none_or(|f| n.split(' ').next() == Some(f));
                    if same_family && !owners.contains(n) {
                        owners.push(n);
                    }
                }
            }
        }
        let owners: Vec<String> = owners.iter().map(|n| format!("`{n}`")).collect();
        let list = match owners.split_last() {
            Some((last, [])) => last.clone(),
            Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
            // An option of other commands than those of the family
            None => return Err(format!("`{long}` cannot be used with a command")),
        };
        return Err(format!("`{long}` is only available with {list}"));
    }
    Ok(())
}

/// The rows of a table of the help: the first column, padded, then the text (on the next line
/// when the first column is too wide).
fn push_row(out: &mut String, first: &str, text: &str) {
    if first.len() + 4 <= COLUMN {
        out.push_str(&format!("  {first:<width$}{text}\n", width = COLUMN - 2));
    } else {
        out.push_str(&format!("  {first}\n{:COLUMN$}{text}\n", ""));
    }
}

fn push_options(out: &mut String, rows: impl Iterator<Item = &'static OptionSpec>) {
    for o in rows {
        let mut first = match o.short {
            Some(s) => format!("{s}, {}", o.long),
            None => o.long.to_string(),
        };
        if !o.value.is_empty() {
            first.push(' ');
            first.push_str(o.value);
        }
        push_row(out, &first, o.help);
    }
}

/// The options that name `command` itself, not only one of its commands.
fn own_options(command: &str) -> impl Iterator<Item = &'static OptionSpec> + '_ {
    OPTIONS
        .iter()
        .filter(move |o| matches!(o.scope, Scope::Only(names) if names.contains(&command)))
}

/// The help of `puy` (`topic` `None`) or of a command (`docs/spec/diagnostics.md` 10.1).
pub fn help(topic: Option<&CommandSpec>) -> String {
    let mut out = String::new();
    let Some(c) = topic else {
        out.push_str(
            "Usage: puy <command> [options] [args]\n       \
             puy [options] <file> [args...]        (same as `puy run`)\n       \
             puy [options] -e '<statements>' [args...]\n       \
             puy help [command]\n       \
             puy help diff [words...]              (the differences from Delphi)\n",
        );
        // WASI starts no other `puy` (`docs/spec/build.md` 8.8)
        if cfg!(not(target_os = "wasi")) {
            out.push_str(
                "       puy +<version> <command> ...          (with that version of puy)\n",
            );
        }
        out.push_str("\nCommands:\n");
        for c in COMMANDS.iter().filter(|c| !c.name.contains(' ')) {
            push_row(&mut out, c.name, c.summary);
        }
        out.push_str("\nOptions:\n");
        push_options(
            &mut out,
            OPTIONS
                .iter()
                .filter(|o| matches!(o.scope, Scope::Common | Scope::Alone)),
        );
        out.push_str("\nRun `puy help <command>` for the options of a command.\n");
        return out;
    };
    out.push_str(&format!(
        "Usage: puy {} {}\n\n{}\n",
        c.name, c.operands, c.about
    ));
    let mut subs = subcommands(c.name).peekable();
    if subs.peek().is_some() {
        out.push_str("\nCommands:\n");
        for s in subs {
            let short = s.name.split_once(' ').map_or(s.name, |(_, n)| n);
            push_row(&mut out, short, s.summary);
        }
        out.push_str(&format!(
            "\nRun `puy help {} <command>` for the options of a command.\n",
            c.name
        ));
        // A command that also does something without one of its commands has options
        if own_options(c.name).next().is_some() {
            out.push_str("\nOptions:\n");
            push_options(&mut out, own_options(c.name));
        }
        return out;
    }
    let mut own = own_options(c.name).peekable();
    if own.peek().is_some() {
        out.push_str("\nOptions:\n");
        push_options(&mut out, own);
    }
    out.push_str("\nRun `puy --help` for the options common to every command.\n");
    out
}

/// The text of a usage error (`docs/spec/diagnostics.md` 10.1): the message and where to find the
/// help (`command`: the command it is about, `None` before one is known). The caller ends it with a
/// line break.
pub fn usage_text(command: Option<&str>, message: &str) -> String {
    let help = match command {
        Some(c) => format!("puy {c} --help"),
        None => "puy --help".to_string(),
    };
    format!("error: {message}\nTry `{help}` for more information.")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Text,
    Json,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Color {
    Auto,
    Always,
    Never,
}

/// The value of `--stdout-buffering` (the same as `PUY_STDOUT_BUFFERING`).
pub use crate::runtime::BufferingSetting as Buffering;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dump {
    Tokens,
    Cst,
    Hir,
    Ir,
    Bytecode,
}

#[derive(Debug, Clone)]
pub struct Options {
    pub format: Format,
    pub color: Color,
    pub defines: Vec<String>,
    /// `--stdout-buffering`. `None` means unspecified (env var `PUY_STDOUT_BUFFERING`, else
    /// `auto`).
    pub stdout_buffering: Option<Buffering>,
    /// `--log-level`, `--log-format`, `--log-output` (over `PUY_LOG_LEVEL`, …).
    pub log_level: Option<puy_core::log::LogLevels>,
    pub log_format: Option<puy_core::log::LogFormat>,
    pub log_output: Option<String>,
    /// `--runtime-info` of `run` (over `PUY_RUNTIME_INFO`).
    pub runtime_info: Option<crate::runtime::RuntimeInfoWhen>,
    /// `--variable-dump` of `run`, `test` and `build` (`docs/spec/exceptions.md` 7.3). For
    /// `run` and `test`, read it from the settings, where `PUY_VARIABLE_DUMP` also counts.
    pub variable_dump: bool,
    /// `--profile`, `--profile-out` and `--profile-waits-out` of `run` (over `PUY_PROFILE`,
    /// `PUY_PROFILE_OUT` and `PUY_PROFILE_WAITS_OUT`), `test` and `bench`.
    pub profile: crate::runtime::ProfileArgs,
    /// `--trace` and the options that go with it of `run` (over `PUY_TRACE` and the others), `test`
    /// and `bench`.
    pub trace: crate::runtime::TraceArgs,
    pub keep_line_endings: bool,
    /// `--locked`: the lock file must not change (`docs/spec/packages.md` 7.2).
    pub locked: bool,
    /// `--dependency-warnings` (`docs/spec/packages.md` 6.5).
    pub dependency_warnings: bool,
    /// `--offline` or `PUY_OFFLINE`: the dependencies come from the cache only
    /// (`docs/spec/packages.md` 6.8).
    pub offline: bool,
    /// `--no-cache` of `run` and `test`: the compiled module is neither taken from the cache nor
    /// kept in it (`docs/spec/packages.md` 13).
    pub no_cache: bool,
    /// `--rebuild-extensions`: Cargo builds the custom `puy` and runtime even when they are up to
    /// date (`docs/spec/build.md` 6.5).
    pub rebuild_extensions: bool,
    /// The options as they were written, each with its value, in their order: what
    /// `TRuntime.SelfCommand` gives again to start the program of `puy run` once more
    /// (`docs/spec/stdlib/Puy.Runtime/README.md` 7).
    pub written: Vec<String>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            format: Format::Text,
            color: Color::Auto,
            defines: Vec::new(),
            stdout_buffering: None,
            log_level: None,
            log_format: None,
            log_output: None,
            runtime_info: None,
            variable_dump: false,
            profile: crate::runtime::ProfileArgs::default(),
            trace: crate::runtime::TraceArgs::default(),
            keep_line_endings: false,
            locked: false,
            dependency_warnings: false,
            offline: false,
            no_cache: false,
            rebuild_extensions: false,
            written: Vec::new(),
        }
    }
}

pub enum Command {
    /// The help of `puy` or of a command, to print as it is
    Help(String),
    Version,
    Run {
        source: super::Source,
        args: Vec<String>,
    },
    Check {
        source: super::Source,
        dump: Option<Dump>,
    },
    Fix {
        file: String,
    },
    /// `puy fmt` (`docs/spec/fmt.md` 6).
    Fmt(FmtArgs),
    Explain {
        code: String,
    },
    /// `puy doc` (`docs/spec/doc-comments.md` 4).
    Doc {
        name: String,
    },
    ApiDump,
    /// `puy help diff`, with the words of the headings to show.
    HelpDiff(Vec<String>),
    Test(TestArgs),
    Serve(ServeArgs),
    I18n(I18nArgs),
    /// `puy sync` (`docs/spec/packages.md` 9.2).
    Sync,
    /// `puy lock`, with the packages of `--upgrade` and the script whose dependencies are
    /// resolved (`docs/spec/packages.md` 9.3).
    Lock {
        upgrade: crate::deps::Upgrade,
        script: Option<String>,
    },
    /// `puy add` (`docs/spec/packages.md` 9.5).
    Add(AddArgs),
    /// `puy remove` (`docs/spec/packages.md` 9.5).
    Remove {
        name: String,
        /// `--member` (`docs/spec/packages.md` 8.3)
        member: Option<String>,
    },
    /// `puy task` (`docs/spec/packages.md` 8.4): the task to run (`None`: list them) and the
    /// arguments after `--`.
    Task {
        #[cfg(not(target_os = "wasi"))]
        name: Option<String>,
        #[cfg(not(target_os = "wasi"))]
        args: Vec<String>,
    },
    /// `puy init` (`docs/spec/packages.md` 9.6).
    Init(InitArgs),
    /// `puy publish` (`docs/spec/packages.md` 9.7).
    Publish(PublishArgs),
    /// `puy cache` (`docs/spec/packages.md` 9.9).
    Cache(CacheCommand),
    /// `puy toolchain` (`docs/spec/build.md` 8.7).
    Toolchain(ToolchainCommand),
    /// `puy licenses` (`docs/spec/packages.md` 11.3).
    Licenses(LicensesArgs),
    /// `puy build` (`docs/spec/build.md` 2).
    Build(Box<BuildArgs>),
    /// `puy extensions` (`docs/spec/build.md` 6.6).
    Extensions,
    /// `puy extensions pack` (`docs/spec/build.md` 6.10).
    ExtensionsPack(
        #[cfg_attr(
            target_os = "wasi",
            expect(dead_code, reason = "WASI loads no libraries to pack")
        )]
        PackArgs,
    ),
    /// The hidden command that describes the shared library of an extension (`prebuilt::pack`).
    DescribeExtension(
        #[cfg_attr(
            target_os = "wasi",
            expect(dead_code, reason = "WASI loads no libraries to pack")
        )]
        String,
    ),
    /// Subcommands for M5 and later.
    Unavailable(String),
    /// The hidden command that runs the embedded program fetching over HTTP, with its arguments
    /// (`http`; `docs/spec/packages.md` 6.4). Not in the usage: only puy runs it.
    Fetch(Vec<String>),
}

/// The target names of `--target` (requirements §9.5; `docs/spec/build.md` 2.4). `web-standalone`
/// is the page of `web` that opens from `file://` (`docs/spec/build.md` 2.10).
pub const TARGETS: &[&str] = &[
    "linux-x64",
    "linux-arm64",
    "linux-x64-musl",
    "linux-arm64-musl",
    "linux-x64-gnu",
    "linux-arm64-gnu",
    "macos-x64",
    "macos-arm64",
    "windows-x64",
    "windows-arm64",
    "wasi",
    "web",
    "web-standalone",
];

/// The arguments of `puy licenses` (`docs/spec/packages.md` 11.3).
#[derive(Debug, Clone, Default)]
pub struct LicensesArgs {
    /// The program (`None`: the package around the working directory)
    pub file: Option<String>,
    /// `--with-text`
    pub with_text: bool,
    /// `--include-toolchain`
    pub include_toolchain: bool,
    /// `--target`
    pub target: Option<String>,
}

/// The arguments of `puy build` (`docs/spec/build.md` 2.1).
#[derive(Debug, Clone, Default)]
pub struct BuildArgs {
    /// The program's name or file (`None`: every program of `bin/`)
    pub what: Option<String>,
    /// `--debug`
    pub debug: bool,
    /// `--emit bytecode`
    pub bytecode: bool,
    /// `--target`
    pub target: Option<String>,
    /// `--compress` (`docs/spec/build.md` 7)
    pub compress: bool,
    /// `-o` / `--output`
    pub output: Option<String>,
    /// The keys of `[executable]` given as options (`--icon` and the others; `docs/spec/build.md`
    /// 2.6): over those of `puy.toml` and inline metadata. `--icon` is a path from the working
    /// directory.
    pub executable: crate::manifest::ExecutableKeys,
}

/// The arguments of `puy extensions pack` (`docs/spec/build.md` 6.10).
#[derive(Debug, Clone)]
#[cfg_attr(
    target_os = "wasi",
    expect(dead_code, reason = "WASI loads no libraries to pack")
)]
pub struct PackArgs {
    /// The shared libraries and the packages (`.puyext`)
    pub inputs: Vec<String>,
    /// `-o` / `--output`
    pub output: Option<String>,
    /// `--name` and `--version`: there when an input is a library
    pub name: Option<String>,
    pub version: Option<String>,
    /// `--units`
    pub units: Option<String>,
}

/// The arguments of `puy fmt` (`docs/spec/fmt.md` 6).
#[derive(Debug, Clone, Default)]
pub struct FmtArgs {
    /// The files and folders (empty for the package; `-` alone for stdin).
    pub paths: Vec<String>,
    /// `--check`
    pub check: bool,
    /// `--stdin-path` of `puy fmt -`
    pub stdin_path: Option<String>,
}

/// What `puy cache` does (`docs/spec/packages.md` 9.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheCommand {
    /// Removes everything
    Clean,
    /// Removes what has not been used for the days of `--max-age` (`None`: of `config.toml`)
    Prune { max_age: Option<u64> },
    /// Shows the size of each kind
    Info,
}

/// What `puy toolchain` does (`docs/spec/build.md` 8.7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolchainCommand {
    /// Fetches the runtime of `target` (`all`: of every target of the releases), or without one the
    /// `puy` of `version`. One of the two is given
    Install {
        version: Option<Wanted>,
        target: Option<String>,
    },
    /// Lists the versions and the runtimes installed
    List,
    /// Removes these versions
    Remove {
        versions: Vec<crate::manifest::Version>,
    },
    /// Removes the versions that have not been used for the days of `--max-age`
    Prune { max_age: Option<u64> },
}

/// The version `puy toolchain install` is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wanted {
    Version(crate::manifest::Version),
    /// The newest release
    Latest,
}

/// The arguments of `puy add` (`docs/spec/packages.md` 9.5).
#[derive(Debug, Clone)]
pub struct AddArgs {
    pub name: String,
    /// The range after `@`, as written
    pub range: Option<String>,
    pub source: AddSource,
    /// `--member`: the member of the workspace (`docs/spec/packages.md` 8.3)
    pub member: Option<String>,
}

/// Where `puy add` takes the dependency from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddSource {
    /// The default source (`sources.default`)
    Default,
    /// `--path`
    Path(String),
    /// `--source`
    Named(String),
    /// `--git`, with `--tag`, `--rev` or `--branch` and its value
    Git {
        url: String,
        reference: Option<(&'static str, String)>,
    },
}

/// The template of `puy init` (`docs/spec/packages.md` 9.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Template {
    Cli,
    Lib,
    Web,
}

/// The arguments of `puy init` (`docs/spec/packages.md` 9.6).
#[derive(Debug, Clone)]
pub struct InitArgs {
    /// The directory (default: the working directory)
    pub dir: Option<String>,
    pub name: Option<String>,
    pub template: Template,
    /// `--from`: the script to make the package from
    pub from: Option<String>,
}

/// The arguments of `puy publish` (`docs/spec/packages.md` 9.7).
#[derive(Debug, Clone)]
pub struct PublishArgs {
    /// `--to`: a name in `[sources]` or a directory
    pub to: String,
    pub dry_run: bool,
    /// `--yank` (`true`) or `--unyank` (`false`) and the version
    pub yank: Option<(String, bool)>,
}

/// The arguments of `puy test` (`docs/spec/test.md` 1).
#[derive(Debug, Clone, Default)]
pub struct TestArgs {
    pub paths: Vec<String>,
    pub filters: Vec<String>,
    pub exact: bool,
    pub seed: Option<i64>,
    /// Seconds; 0 for no limit.
    pub timeout: u64,
    pub jobs: Option<usize>,
    pub shuffle: bool,
    pub show_output: bool,
    pub junit: Option<String>,
    /// `--coverage`, or `--coverage-lcov`, which asks for it (`docs/spec/test.md` 16).
    pub coverage: bool,
    pub coverage_lcov: Option<String>,
    /// `--update`: the snapshots that differ or are missing are written (`docs/spec/test.md` 12).
    pub update: bool,
    /// `puy bench` (`docs/spec/test.md` 15): the tests are its benchmarks.
    pub bench: Option<BenchArgs>,
}

impl TestArgs {
    /// The command: `test` or `bench`.
    pub fn command(&self) -> &'static str {
        if self.bench.is_some() {
            "bench"
        } else {
            "test"
        }
    }
}

/// The options of `puy bench` (`docs/spec/test.md` 15.1).
#[derive(Debug, Clone)]
pub struct BenchArgs {
    /// `--bench-time`: how long one measurement runs at least.
    pub time: std::time::Duration,
    /// `--count`: how many times each benchmark is measured.
    pub count: u32,
    /// `--debug`
    pub debug: bool,
    /// `--compare`: the file of the results to compare with.
    pub compare: Option<String>,
}

impl Default for BenchArgs {
    fn default() -> Self {
        Self {
            time: std::time::Duration::from_secs(1),
            count: 5,
            debug: false,
            compare: None,
        }
    }
}

/// The arguments of `puy serve` (`docs/spec/serve.md` 1).
#[derive(Debug, Clone)]
pub struct ServeArgs {
    pub directory: String,
    pub bind: std::net::IpAddr,
    pub port: u16,
    pub listing: bool,
    /// `--serve-index-for-missing`: `index.html` for a missing path without an extension.
    pub index_for_missing: bool,
    /// `--tls-cert` and `--tls-key`: the PEM files of HTTPS, both or neither.
    pub tls: Option<(String, String)>,
}

/// A subcommand of `puy i18n` (`docs/spec/i18n.md` 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum I18nCommand {
    Extract,
    Update,
    Init,
    Check,
}

/// The arguments of `puy i18n` (`docs/spec/i18n.md` 1).
#[derive(Debug, Clone)]
pub struct I18nArgs {
    pub command: I18nCommand,
    /// The programs (or units) to extract from; the language tag of `init`.
    pub operands: Vec<String>,
    /// `-o` of `extract`.
    pub output: String,
    /// `--dir` of `update`, `init` and `check`.
    pub dir: String,
}

pub struct Parsed {
    pub command: Command,
    pub options: Options,
}

/// The value of `option`, `--profile-out`, `--profile-waits-out` or `--trace-out`.
fn file_name_of(option: &str, v: &str) -> Result<String, String> {
    if v.is_empty() || v.starts_with("--") {
        return Err(usage_error(&format!("`{option}` needs a file name")));
    }
    Ok(v.to_string())
}

/// Takes the value `v` of `option`, one of the options of the trace but `--trace`.
fn trace_option(
    trace: &mut crate::runtime::TraceArgs,
    option: &str,
    v: &str,
) -> Result<(), String> {
    let invalid =
        |expected: &str| usage_error(&format!("invalid value `{v}` for `{option}`: {expected}"));
    match option {
        "--trace-events" => {
            let events = puy_core::vm::TraceEvents::parse(v)
                .ok_or_else(|| invalid(puy_core::vm::TRACE_EVENTS_EXPECTED))?;
            trace.events = Some(events);
        }
        "--trace-format" => {
            let format = puy_core::log::LogFormat::parse(v)
                .ok_or_else(|| invalid("expected `text` or `json`"))?;
            trace.format = Some(format);
        }
        "--trace-limit" => {
            let limit = v
                .parse()
                .map_err(|_| invalid(crate::runtime::TRACE_LIMIT_EXPECTED))?;
            trace.limit = Some(limit);
        }
        "--trace-refs" => {
            let classes = puy_core::vm::split_trace_names(v)
                .ok_or_else(|| usage_error("`--trace-refs` needs the name of a class"))?;
            trace.refs.extend(classes);
        }
        _ => trace.out = Some(file_name_of(option, v)?),
    }
    Ok(())
}

/// The options [`trace_option`] takes: those of the trace with a value.
const TRACE_OPTIONS: [&str; 5] = [
    "--trace-events",
    "--trace-format",
    "--trace-limit",
    "--trace-out",
    "--trace-refs",
];

/// The value of `--runtime-info` (the same as `PUY_RUNTIME_INFO`).
fn runtime_info_when(v: &str) -> Result<crate::runtime::RuntimeInfoWhen, String> {
    crate::runtime::RuntimeInfoWhen::parse(v).ok_or_else(|| {
        usage_error(&format!(
            "invalid value `{v}` for `--runtime-info`: expected `startup`, `exit` or `both`"
        ))
    })
}

/// The message of a usage error; [`parse`] adds where to find the help ([`usage_text`]).
fn usage_error(msg: &str) -> String {
    msg.to_string()
}

/// Program arguments (`ParamStr`). Invalid parts of OS strings become U+FFFD (`semantics.md` 6.2).
fn prog_arg(a: &OsString) -> String {
    a.to_string_lossy().into_owned()
}

fn to_str(a: &OsString) -> Result<String, String> {
    a.to_str()
        .map(|s| s.to_string())
        .ok_or_else(|| usage_error("argument is not valid Unicode"))
}

/// Parses the arguments. An error is the text of a usage error ([`usage_text`]).
pub fn parse(argv: &[OsString]) -> Result<Parsed, String> {
    // The command a usage error is about (two words for a command of `i18n`, `cache`, `toolchain`
    // or `extensions`)
    let mut topic: Option<String> = None;
    parse_with(argv, &mut topic).map_err(|message| usage_text(topic.as_deref(), &message))
}

/// The usage error for an unknown command of `family` (`i18n`, `cache`, `toolchain`,
/// `extensions`), listing the commands of the table.
fn unknown_subcommand(family: &str, sub: &str) -> String {
    let names: Vec<String> = subcommands(family)
        .map(|s| format!("`{}`", s.name.split_once(' ').map_or(s.name, |(_, n)| n)))
        .collect();
    let (last, rest) = names.split_last().expect("a command with commands");
    if rest.is_empty() {
        return format!("unknown `{family}` command `{sub}`: expected {last}");
    }
    format!(
        "unknown `{family}` command `{sub}`: expected {} or {last}",
        rest.join(", ")
    )
}

/// `puy help [command [command]]` and `puy help diff [words...]`, or `--help` after a command with `names` its name (and the
/// first operand, which names the command of `i18n` or `cache`).
fn help_for(names: &[String], topic: &mut Option<String>) -> Result<Command, String> {
    // `puy help --help` is the help of `puy`, as `puy help`
    let Some(first) = names
        .first()
        .filter(|n| !matches!(n.as_str(), "-h" | "--help"))
    else {
        return Ok(Command::Help(help(None)));
    };
    if first == "diff" {
        if let Some(option) = names[1..].iter().find(|w| w.starts_with('-')) {
            return Err(format!(
                "`help diff` takes words, not the option `{option}`"
            ));
        }
        return Ok(Command::HelpDiff(names[1..].to_vec()));
    }
    if UNAVAILABLE.contains(&first.as_str()) {
        return Ok(Command::Unavailable(first.clone()));
    }
    let Some(spec) = command_spec(first).filter(|c| !c.name.contains(' ')) else {
        return Err(format!("unknown command `{first}`"));
    };
    *topic = Some(spec.name.to_string());
    let spec = match names.get(1) {
        None => spec,
        Some(sub) => {
            if subcommands(spec.name).next().is_none() {
                return Err(format!("`{}` has no commands", spec.name));
            }
            match command_spec(&format!("{} {sub}", spec.name)) {
                Some(s) => s,
                None => return Err(unknown_subcommand(spec.name, sub)),
            }
        }
    };
    if names.len() > 2 {
        return Err(
            "`help` takes a command and, for `i18n`, `cache`, `toolchain` and `extensions`, one of \
             its commands"
                .into(),
        );
    }
    Ok(Command::Help(help(Some(spec))))
}

fn parse_with(argv: &[OsString], topic: &mut Option<String>) -> Result<Parsed, String> {
    let mut opts = Options::default();
    if argv.first().is_some_and(|a| a == crate::http::COMMAND) {
        let args = argv[1..].iter().map(prog_arg).collect();
        return Ok(Parsed {
            options: opts,
            command: Command::Fetch(args),
        });
    }
    if let [name, path] = argv
        && name == crate::prebuilt::DESCRIBE_COMMAND
    {
        return Ok(Parsed {
            options: opts,
            command: Command::DescribeExtension(to_str(path)?),
        });
    }
    let mut i = 0;
    let mut dump: Option<Dump> = None;
    let mut eval: Option<String> = None;
    let mut command: Option<String> = None;
    // Leading options and subcommand
    let mut positional: Vec<String> = Vec::new();
    let mut rest: Vec<String> = Vec::new();
    let mut test = TestArgs {
        timeout: 60,
        ..Default::default()
    };
    let mut bench = BenchArgs::default();
    // The options given (long names), to refuse those of another command
    let mut given: Vec<&'static str> = Vec::new();
    let mut serve = ServeArgs {
        directory: ".".to_string(),
        bind: std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
        port: 8000,
        listing: true,
        index_for_missing: false,
        tls: None,
    };
    let mut tls_cert: Option<String> = None;
    let mut tls_key: Option<String> = None;
    // `-o` and `--dir` of `i18n`
    let mut i18n_output: Option<String> = None;
    let mut i18n_dir: Option<String> = None;
    // `--version` and `--units` of `extensions pack`
    let mut pack_version: Option<String> = None;
    let mut pack_units: Option<String> = None;
    let mut upgrade = false;
    let mut add_path: Option<String> = None;
    // `--member` of `add` and `remove`
    let mut member: Option<String> = None;
    let mut add_source: Option<String> = None;
    let mut add_git: Option<String> = None;
    let mut add_ref: Option<(&'static str, String)> = None;
    let mut init_name: Option<String> = None;
    let mut init_template: Option<Template> = None;
    let mut init_from: Option<String> = None;
    let mut publish_to: Option<String> = None;
    let mut dry_run = false;
    let mut max_age = None;
    let mut licenses = LicensesArgs::default();
    let mut yank: Option<(String, bool)> = None;
    let mut build = BuildArgs::default();
    let mut fmt = FmtArgs::default();
    // Where the option before this argument started, to keep it as it was written with its value
    let mut option_start: Option<usize> = None;
    while i < argv.len() {
        if let Some(start) = option_start.take() {
            opts.written.extend(argv[start..i].iter().map(prog_arg));
        }
        let a = to_str(&argv[i])?;
        i += 1;
        if let Some(o) = option_spec(&a) {
            given.push(o.long);
            option_start = Some(i - 1);
        }
        match a.as_str() {
            // After a command, the help of the command (of `i18n extract` when the operand names
            // one of the commands of `i18n`)
            "-h" | "--help" => {
                let mut names: Vec<String> = command.iter().cloned().collect();
                if let (Some(c), Some(sub)) = (&command, positional.first())
                    && command_spec(&format!("{c} {sub}")).is_some()
                {
                    names.push(sub.clone());
                }
                return Ok(Parsed {
                    command: help_for(&names, topic)?,
                    options: opts,
                });
            }
            "help" if command.is_none() && positional.is_empty() => {
                let names = argv[i..]
                    .iter()
                    .map(to_str)
                    .collect::<Result<Vec<_>, _>>()?;
                return Ok(Parsed {
                    command: help_for(&names, topic)?,
                    options: opts,
                });
            }
            // The version of the extension (`extensions pack`)
            "--version" if command.as_deref() == Some("extensions") => {
                pack_version = Some(next_value(argv, &mut i, "--version")?);
            }
            "-V" if command.as_deref() == Some("extensions") => {
                return Err(usage_error("`-V` cannot be used with a command"));
            }
            "--units" => {
                pack_units = Some(next_value(argv, &mut i, "--units")?);
            }
            "-V" | "--version" => {
                // After a command, refused with the options of other commands (`check_options`)
                if command.is_none() {
                    return Ok(Parsed {
                        command: Command::Version,
                        options: opts,
                    });
                }
            }
            "--format" => {
                let v = next_value(argv, &mut i, "--format")?;
                opts.format = match v.as_str() {
                    "text" => Format::Text,
                    "json" => Format::Json,
                    _ => {
                        return Err(usage_error(&format!(
                            "invalid value `{v}` for `--format`: expected `text` or `json`"
                        )));
                    }
                };
            }
            "--color" => {
                let v = next_value(argv, &mut i, "--color")?;
                opts.color = match v.as_str() {
                    "auto" => Color::Auto,
                    "always" => Color::Always,
                    "never" => Color::Never,
                    _ => {
                        return Err(usage_error(&format!(
                            "invalid value `{v}` for `--color`: expected `auto`, `always` or `never`"
                        )));
                    }
                };
            }
            "--define" => {
                let v = next_value(argv, &mut i, "--define")?;
                if !puy_core::directives::is_symbol_name(&v) {
                    return Err(usage_error(&format!(
                        "invalid value `{v}` for `--define`: expected a symbol name"
                    )));
                }
                opts.defines.push(v);
            }
            "--stdout-buffering" => {
                let v = next_value(argv, &mut i, "--stdout-buffering")?;
                opts.stdout_buffering = match Buffering::parse(&v) {
                    Some(b) => Some(b),
                    None => {
                        return Err(usage_error(&format!(
                            "invalid value `{v}` for `--stdout-buffering`: expected `auto`, `line`, `full` or `none`"
                        )));
                    }
                };
            }
            "--log-level" => {
                let v = next_value(argv, &mut i, "--log-level")?;
                opts.log_level = match puy_core::log::LogLevels::parse(&v) {
                    Some(l) => Some(l),
                    None => {
                        return Err(usage_error(&format!(
                            "invalid value `{v}` for `--log-level`: {}",
                            puy_core::log::LOG_LEVELS_EXPECTED
                        )));
                    }
                };
            }
            "--log-format" => {
                let v = next_value(argv, &mut i, "--log-format")?;
                opts.log_format = match puy_core::log::LogFormat::parse(&v) {
                    Some(f) => Some(f),
                    None => {
                        return Err(usage_error(&format!(
                            "invalid value `{v}` for `--log-format`: expected `text` or `json`"
                        )));
                    }
                };
            }
            "--log-output" => {
                let v = next_value(argv, &mut i, "--log-output")?;
                if v.is_empty() {
                    return Err(usage_error(
                        "invalid value `` for `--log-output`: expected `stderr`, `stdout` or a file",
                    ));
                }
                opts.log_output = Some(v);
            }
            "--runtime-info" => {
                let v = next_value(argv, &mut i, "--runtime-info")?;
                opts.runtime_info = Some(runtime_info_when(&v)?);
            }
            s if s.starts_with("--runtime-info=") => {
                opts.runtime_info = Some(runtime_info_when(&s["--runtime-info=".len()..])?);
            }
            "--variable-dump" => opts.variable_dump = true,
            "--profile" => opts.profile.on = true,
            "--profile-out" => {
                let v = next_value(argv, &mut i, "--profile-out")?;
                opts.profile.out = Some(file_name_of("--profile-out", &v)?);
            }
            s if s.starts_with("--profile-out=") => {
                let v = &s["--profile-out=".len()..];
                opts.profile.out = Some(file_name_of("--profile-out", v)?);
            }
            "--profile-waits-out" => {
                let v = next_value(argv, &mut i, "--profile-waits-out")?;
                opts.profile.waits_out = Some(file_name_of("--profile-waits-out", &v)?);
            }
            s if s.starts_with("--profile-waits-out=") => {
                let v = &s["--profile-waits-out=".len()..];
                opts.profile.waits_out = Some(file_name_of("--profile-waits-out", v)?);
            }
            "--trace" => opts.trace.on = true,
            s if s.starts_with("--trace=") => {
                let v = &s["--trace=".len()..];
                let names = puy_core::vm::split_trace_names(v).ok_or_else(|| {
                    usage_error("`--trace=` needs the name of a unit or a function")
                })?;
                opts.trace.on = true;
                opts.trace.names.extend(names);
            }
            "--trace-values" => opts.trace.values = true,
            s if TRACE_OPTIONS.contains(&s) => {
                let v = next_value(argv, &mut i, s)?;
                trace_option(&mut opts.trace, s, &v)?;
            }
            s if s
                .split_once('=')
                .is_some_and(|(o, _)| TRACE_OPTIONS.contains(&o)) =>
            {
                let (option, v) = s.split_once('=').expect("the guard saw it");
                trace_option(&mut opts.trace, option, v)?;
            }
            "--debug" => {
                build.debug = true;
            }
            "--compress" => {
                build.compress = true;
            }
            "--emit" => {
                let v = next_value(argv, &mut i, "--emit")?;
                if v != "bytecode" {
                    return Err(usage_error(&format!(
                        "invalid value `{v}` for `--emit`: expected `bytecode`"
                    )));
                }
                build.bytecode = true;
            }
            "--target" => {
                let v = next_value(argv, &mut i, "--target")?;
                // `all` is for `toolchain install` only: refused for `build` once the command
                // is known
                if v != "all" && !TARGETS.contains(&v.as_str()) {
                    return Err(invalid_target(&v));
                }
                build.target = Some(v);
            }
            "--icon" | "--product-name" | "--company" | "--copyright" => {
                let v = next_value(argv, &mut i, &a)?;
                let e = &mut build.executable;
                *match a.as_str() {
                    "--icon" => &mut e.icon,
                    "--product-name" => &mut e.product_name,
                    "--company" => &mut e.company,
                    _ => &mut e.copyright,
                } = Some(ExecutableSource::Argument.setting(v));
            }
            "--dpi-aware" | "--require-admin" | "--separate-extensions" => {
                let v = next_value(argv, &mut i, &a)?;
                let flag = match v.as_str() {
                    "true" => true,
                    "false" => false,
                    _ => {
                        return Err(usage_error(&format!(
                            "invalid value `{v}` for `{a}`: expected `true` or `false`"
                        )));
                    }
                };
                *match a.as_str() {
                    "--dpi-aware" => &mut build.executable.dpi_aware,
                    "--require-admin" => &mut build.executable.require_admin,
                    _ => &mut build.executable.separate_extensions,
                } = Some(ExecutableSource::Argument.setting(flag));
            }
            "--subsystem" => {
                let v = next_value(argv, &mut i, "--subsystem")?;
                match v.as_str() {
                    "console" => {
                        build.executable.subsystem = Some(ExecutableSource::Argument.setting(v))
                    }
                    // As `subsystem = "gui"` in `[executable]` (`docs/spec/build.md` 2.6)
                    "gui" => {
                        return Err(usage_error(
                            "`--subsystem gui` is not supported yet (planned for M8)",
                        ));
                    }
                    _ => {
                        return Err(usage_error(&format!(
                            "invalid value `{v}` for `--subsystem`: expected `console` or `gui`"
                        )));
                    }
                }
            }
            "--keep-line-endings" => opts.keep_line_endings = true,
            "--locked" => opts.locked = true,
            "--offline" => opts.offline = true,
            "--dependency-warnings" => opts.dependency_warnings = true,
            "--no-cache" => opts.no_cache = true,
            "--rebuild-extensions" => opts.rebuild_extensions = true,
            "--upgrade" => upgrade = true,
            "--with-text" => licenses.with_text = true,
            "--include-toolchain" => licenses.include_toolchain = true,
            "--max-age" => {
                max_age = Some(next_value(argv, &mut i, "--max-age")?);
            }
            "--member" => {
                member = Some(next_value(argv, &mut i, "--member")?);
            }
            "--path" => {
                add_path = Some(next_value(argv, &mut i, "--path")?);
            }
            "--source" => {
                add_source = Some(next_value(argv, &mut i, "--source")?);
            }
            "--git" => {
                add_git = Some(next_value(argv, &mut i, "--git")?);
            }
            "--tag" | "--rev" | "--branch" => {
                let name = match a.as_str() {
                    "--tag" => "--tag",
                    "--rev" => "--rev",
                    _ => "--branch",
                };
                let value = next_value(argv, &mut i, name)?;
                if let Some((first, _)) = add_ref.replace((name, value)) {
                    return Err(usage_error(&format!(
                        "`{first}` and `{name}` cannot be combined"
                    )));
                }
            }
            "--name" => {
                init_name = Some(next_value(argv, &mut i, "--name")?);
            }
            "--template" => {
                let v = next_value(argv, &mut i, "--template")?;
                init_template = Some(match v.as_str() {
                    "cli" => Template::Cli,
                    "lib" => Template::Lib,
                    "web" => Template::Web,
                    _ => {
                        return Err(usage_error(&format!(
                            "invalid value `{v}` for `--template`: expected `cli`, `lib` or `web`"
                        )));
                    }
                });
            }
            "--from" => {
                init_from = Some(next_value(argv, &mut i, "--from")?);
            }
            "--to" => {
                publish_to = Some(next_value(argv, &mut i, "--to")?);
            }
            "--dry-run" => {
                dry_run = true;
            }
            "--yank" | "--unyank" => {
                let on = a == "--yank";
                let name = if on { "--yank" } else { "--unyank" };
                if yank.is_some() {
                    return Err(usage_error("`--yank` and `--unyank` cannot be combined"));
                }
                yank = Some((next_value(argv, &mut i, name)?, on));
            }
            "--check" => {
                fmt.check = true;
            }
            "--stdin-path" => {
                fmt.stdin_path = Some(next_value(argv, &mut i, "--stdin-path")?);
            }
            "--filter" => {
                test.filters.push(next_value(argv, &mut i, "--filter")?);
            }
            "--exact" => {
                test.exact = true;
            }
            "--bench-time" => {
                let v = next_value(argv, &mut i, "--bench-time")?;
                bench.time = v
                    .parse::<f64>()
                    .ok()
                    .filter(|s| s.is_finite() && *s > 0.0 && *s <= 3600.0)
                    .map(std::time::Duration::from_secs_f64)
                    .ok_or_else(|| {
                        usage_error(&format!(
                            "invalid value `{v}` for `--bench-time`: expected a number of seconds above 0 and up to 3600"
                        ))
                    })?;
            }
            "--count" => {
                let v = next_value(argv, &mut i, "--count")?;
                bench.count = v
                    .parse::<u32>()
                    .ok()
                    .filter(|&n| (1..=1000).contains(&n))
                    .ok_or_else(|| {
                        usage_error(&format!(
                            "invalid value `{v}` for `--count`: expected an integer from 1 to 1000"
                        ))
                    })?;
            }
            "--compare" => {
                let path = next_value(argv, &mut i, "--compare")?;
                if path.is_empty() || path.starts_with("--") {
                    return Err(usage_error("`--compare` needs a file name"));
                }
                bench.compare = Some(path);
            }
            "--show-output" => {
                test.show_output = true;
            }
            "--update" => {
                test.update = true;
            }
            "--junit" => {
                let path = next_value(argv, &mut i, "--junit")?;
                if path.is_empty() || path.starts_with("--") {
                    return Err(usage_error("`--junit` needs a file name"));
                }
                test.junit = Some(path);
            }
            "--coverage" => {
                test.coverage = true;
            }
            "--coverage-lcov" => {
                let path = next_value(argv, &mut i, "--coverage-lcov")?;
                if path.is_empty() || path.starts_with("--") {
                    return Err(usage_error("`--coverage-lcov` needs a file name"));
                }
                test.coverage = true;
                test.coverage_lcov = Some(path);
            }
            "--seed" => {
                let v = next_value(argv, &mut i, "--seed")?;
                test.seed = Some(v.parse::<i64>().map_err(|_| {
                    usage_error(&format!(
                        "invalid value `{v}` for `--seed`: expected an integer from {} to {}",
                        i64::MIN,
                        i64::MAX
                    ))
                })?);
            }
            "--timeout" => {
                let v = next_value(argv, &mut i, "--timeout")?;
                test.timeout = v.parse::<u64>().map_err(|_| {
                    usage_error(&format!(
                        "invalid value `{v}` for `--timeout`: expected a number of seconds (0 for no limit)"
                    ))
                })?;
            }
            "--jobs" | "-j" => {
                let v = next_value(argv, &mut i, "--jobs")?;
                test.jobs = Some(v.parse::<usize>().ok().filter(|&n| n > 0).ok_or_else(|| {
                    usage_error(&format!("`--jobs` expects a positive integer, found `{v}`"))
                })?);
            }
            "--shuffle" => {
                test.shuffle = true;
            }
            "--port" => {
                let v = next_value(argv, &mut i, "--port")?;
                serve.port = parse_port(&v).ok_or_else(|| {
                    usage_error(&format!(
                        "invalid value `{v}` for `--port`: expected a number from 0 to 65535"
                    ))
                })?;
            }
            "--bind" => {
                let v = next_value(argv, &mut i, "--bind")?;
                serve.bind = v.parse().map_err(|_| {
                    usage_error(&format!(
                        "invalid value `{v}` for `--bind`: expected an IPv4 or IPv6 address"
                    ))
                })?;
            }
            "--no-listing" => {
                serve.listing = false;
            }
            "--serve-index-for-missing" => {
                serve.index_for_missing = true;
            }
            "--tls-cert" => {
                tls_cert = Some(next_value(argv, &mut i, "--tls-cert")?);
            }
            "--tls-key" => {
                tls_key = Some(next_value(argv, &mut i, "--tls-key")?);
            }
            "-o" | "--output" => {
                i18n_output = Some(next_value(argv, &mut i, "--output")?);
            }
            "--dir" => {
                i18n_dir = Some(next_value(argv, &mut i, "--dir")?);
            }
            "--dump" => {
                let v = next_value(argv, &mut i, "--dump")?;
                dump = Some(match v.as_str() {
                    "tokens" => Dump::Tokens,
                    "cst" => Dump::Cst,
                    "hir" => Dump::Hir,
                    "ir" => Dump::Ir,
                    "bytecode" => Dump::Bytecode,
                    _ => {
                        return Err(usage_error(&format!(
                            "invalid value `{v}` for `--dump`: expected `tokens`, `cst`, `hir`, `ir` or `bytecode`"
                        )));
                    }
                });
            }
            "-e" => {
                let v = next_value(argv, &mut i, "-e")?;
                eval = Some(v);
                // The rest are program arguments
                while i < argv.len() {
                    rest.push(prog_arg(&argv[i]));
                    i += 1;
                }
                break;
            }
            "--" => {
                while i < argv.len() {
                    rest.push(prog_arg(&argv[i]));
                    i += 1;
                }
                break;
            }
            s if s.starts_with('-') && s != "-" => {
                return Err(usage_error(&format!("unknown option `{s}`")));
            }
            s => {
                if command.is_none() && UNAVAILABLE.contains(&s) {
                    command = Some(s.to_string());
                    continue;
                }
                if command.is_none()
                    && let Some(c) = command_spec(s).filter(|c| !c.name.contains(' '))
                {
                    command = Some(s.to_string());
                    *topic = Some(c.name.to_string());
                    continue;
                }
                positional.push(s.to_string());
                // Everything after the file is program arguments (the `run` and shebang forms)
                if command.as_deref() == Some("run") || command.is_none() {
                    while i < argv.len() {
                        rest.push(prog_arg(&argv[i]));
                        i += 1;
                    }
                    break;
                }
            }
        }
    }
    if let Some(start) = option_start {
        opts.written.extend(argv[start..i].iter().map(prog_arg));
    }
    let cmd = command.as_deref().unwrap_or("run");
    check_options(&given, cmd)?;
    // The WASI runtime does not write the runtime information
    if cfg!(target_os = "wasi") && opts.runtime_info.is_some() {
        return Err(usage_error(
            "`--runtime-info` is not available on this target",
        ));
    }
    if opts.profile.on {
        // The clock of the profiler is a thread, which WASI does not have
        if cfg!(target_os = "wasi") {
            return Err(usage_error("`--profile` is not available on this target"));
        }
        // The times measured with it are not those of the benchmarks
        if bench.compare.is_some() {
            return Err(usage_error(
                "`--profile` and `--compare` cannot be combined",
            ));
        }
        // Each would slow down what the other measures
        if test.coverage {
            return Err(usage_error(
                "`--profile` and `--coverage` cannot be combined",
            ));
        }
    } else if opts.profile.out.is_some() {
        return Err(usage_error("`--profile-out` needs `--profile`"));
    } else if opts.profile.waits_out.is_some() {
        return Err(usage_error("`--profile-waits-out` needs `--profile`"));
    }
    let trace = &opts.trace;
    let traces = match (trace.on, !trace.refs.is_empty()) {
        (true, _) => Some("--trace"),
        (false, true) => Some("--trace-refs"),
        (false, false) => None,
    };
    if let Some(option) = traces {
        // The numbers would be of the trace, and each would slow down what the other measures
        for (other, given) in [
            ("--compare", bench.compare.is_some()),
            ("--profile", opts.profile.on),
            ("--coverage", test.coverage),
        ] {
            if given {
                return Err(usage_error(&format!(
                    "`{option}` and `{other}` cannot be combined"
                )));
            }
        }
    }
    // What is of the records of `--trace` only, and what is of any
    for (option, given) in [
        ("--trace-events", trace.events.is_some()),
        ("--trace-values", trace.values),
    ] {
        if given && !trace.on {
            return Err(usage_error(&format!("`{option}` needs `--trace`")));
        }
    }
    for (option, given) in [
        ("--trace-format", trace.format.is_some()),
        ("--trace-limit", trace.limit.is_some()),
        ("--trace-out", trace.out.is_some()),
    ] {
        if given && traces.is_none() {
            return Err(usage_error(&format!(
                "`{option}` needs `--trace` or `--trace-refs`"
            )));
        }
    }
    if cmd == "build" {
        build.output = i18n_output.take();
    }
    if (cmd == "build" || cmd == "licenses")
        && let Some(t) = build.target.as_deref().filter(|t| *t == "all")
    {
        return Err(invalid_target(t));
    }
    if let Some(stmts) = eval {
        if command.is_some() || !positional.is_empty() {
            return Err(usage_error(
                "`-e` cannot be combined with a command or a file",
            ));
        }
        let mut args = rest;
        if args.first().is_some_and(|a| a == "--") {
            args.remove(0);
        }
        return Ok(Parsed {
            command: Command::Run {
                source: super::Source::Eval(stmts),
                args,
            },
            options: opts,
        });
    }
    match cmd {
        "run" => {
            let Some(target) = positional.first().cloned() else {
                return Err(usage_error("`run` needs a file"));
            };
            let mut args = rest;
            if args.first().is_some_and(|a| a == "--") {
                args.remove(0);
            }
            let source = if target == "-" {
                super::Source::Stdin
            } else {
                super::Source::File(target)
            };
            Ok(Parsed {
                command: Command::Run { source, args },
                options: opts,
            })
        }
        "check" => {
            if positional.len() + rest.len() != 1 {
                return Err(usage_error("`check` takes exactly one file"));
            }
            let target = positional
                .first()
                .cloned()
                .unwrap_or_else(|| rest[0].clone());
            if dump.is_some() && opts.format == Format::Json {
                return Err(usage_error("`--dump` cannot be used with `--format json`"));
            }
            let source = if target == "-" {
                super::Source::Stdin
            } else {
                super::Source::File(target)
            };
            Ok(Parsed {
                command: Command::Check { source, dump },
                options: opts,
            })
        }
        "fix" => {
            if positional.len() + rest.len() != 1 {
                return Err(usage_error("`fix` takes exactly one file"));
            }
            let target = positional
                .first()
                .cloned()
                .unwrap_or_else(|| rest[0].clone());
            if target == "-" {
                return Err(usage_error("`fix` cannot read from stdin"));
            }
            Ok(Parsed {
                command: Command::Fix { file: target },
                options: opts,
            })
        }
        "fmt" => {
            fmt.paths = positional.into_iter().chain(rest).collect();
            let stdin = fmt.paths.iter().any(|p| p == "-");
            if stdin && fmt.paths.len() > 1 {
                return Err(usage_error(
                    "`fmt -` formats stdin alone; it takes no other path",
                ));
            }
            if !stdin && fmt.stdin_path.is_some() {
                return Err(usage_error("`--stdin-path` is only available with `fmt -`"));
            }
            // The formatted text goes to stdout, where the JSON would go
            if stdin && !fmt.check && opts.format == Format::Json {
                return Err(usage_error(
                    "`fmt -` writes the formatted text to stdout; `--format json` needs `--check`",
                ));
            }
            Ok(Parsed {
                command: Command::Fmt(fmt),
                options: opts,
            })
        }
        "sync" | "lock" => {
            let mut names: Vec<String> = positional.into_iter().chain(rest).collect();
            // A script comes first: no package name ends with `.pas` (`docs/spec/packages.md` 9.3)
            let script = (cmd == "lock" && names.first().is_some_and(|n| n.ends_with(".pas")))
                .then(|| names.remove(0));
            if cmd == "sync" {
                if !names.is_empty() {
                    return Err(usage_error("`sync` takes no arguments"));
                }
                return Ok(Parsed {
                    command: Command::Sync,
                    options: opts,
                });
            }
            let upgrade = match (upgrade, names.is_empty()) {
                (false, true) => crate::deps::Upgrade::None,
                (false, false) => {
                    return Err(usage_error(
                        "`lock` takes package names only with `--upgrade`",
                    ));
                }
                (true, true) => crate::deps::Upgrade::All,
                (true, false) => crate::deps::Upgrade::Only(names.into_iter().collect()),
            };
            Ok(Parsed {
                command: Command::Lock { upgrade, script },
                options: opts,
            })
        }
        "add" | "remove" | "init" | "publish" => {
            let operands: Vec<String> = positional.into_iter().chain(rest).collect();
            package_command(
                cmd,
                operands,
                PackageOptions {
                    member,
                    add_path,
                    add_source,
                    add_git,
                    add_ref,
                    init_name,
                    init_template,
                    init_from,
                    publish_to,
                    dry_run,
                    yank,
                },
            )
            .map(|command| Parsed {
                command,
                options: opts,
            })
        }
        "explain" => {
            if positional.len() + rest.len() != 1 {
                return Err(usage_error("`explain` takes exactly one error code"));
            }
            let code = positional
                .first()
                .cloned()
                .unwrap_or_else(|| rest[0].clone());
            Ok(Parsed {
                command: Command::Explain { code },
                options: opts,
            })
        }
        "doc" => {
            let mut names = positional.into_iter().chain(rest);
            let (Some(name), None) = (names.next(), names.next()) else {
                return Err(usage_error("`doc` takes exactly one name"));
            };
            Ok(Parsed {
                command: Command::Doc { name },
                options: opts,
            })
        }
        "api-dump" => {
            if !positional.is_empty() || !rest.is_empty() {
                return Err(usage_error("`api-dump` takes no arguments"));
            }
            Ok(Parsed {
                command: Command::ApiDump,
                options: opts,
            })
        }
        "test" => {
            test.paths = positional.into_iter().chain(rest).collect();
            Ok(Parsed {
                command: Command::Test(test),
                options: opts,
            })
        }
        "bench" => {
            test.paths = positional.into_iter().chain(rest).collect();
            bench.debug = build.debug;
            test.bench = Some(bench);
            Ok(Parsed {
                command: Command::Test(test),
                options: opts,
            })
        }
        "serve" => {
            let mut dirs = positional.into_iter().chain(rest);
            if let Some(dir) = dirs.next() {
                serve.directory = dir;
            }
            if dirs.next().is_some() {
                return Err(usage_error("`serve` takes at most one directory"));
            }
            serve.tls = match (tls_cert, tls_key) {
                (Some(cert), Some(key)) => Some((cert, key)),
                (None, None) => None,
                (Some(_), None) => return Err(usage_error("`--tls-cert` needs `--tls-key`")),
                (None, Some(_)) => return Err(usage_error("`--tls-key` needs `--tls-cert`")),
            };
            Ok(Parsed {
                command: Command::Serve(serve),
                options: opts,
            })
        }
        "i18n" => {
            let mut operands = positional.into_iter().chain(rest);
            let command = match operands.next().as_deref() {
                Some("extract") => I18nCommand::Extract,
                Some("update") => I18nCommand::Update,
                Some("init") => I18nCommand::Init,
                Some("check") => I18nCommand::Check,
                Some(other) => return Err(unknown_subcommand("i18n", other)),
                None => {
                    return Err(usage_error(
                        "`i18n` needs a command: `extract`, `update`, `init` or `check`",
                    ));
                }
            };
            let operands: Vec<String> = operands.collect();
            let name = match command {
                I18nCommand::Extract => "extract",
                I18nCommand::Update => "update",
                I18nCommand::Init => "init",
                I18nCommand::Check => "check",
            };
            *topic = Some(format!("i18n {name}"));
            if command == I18nCommand::Extract && i18n_dir.is_some() {
                return Err(usage_error(
                    "`--dir` is not available with `i18n extract`; use `--output`",
                ));
            }
            check_options(&given, &format!("i18n {name}"))?;
            if operands.iter().any(|o| o == "-") {
                return Err(usage_error("`i18n` cannot read from stdin"));
            }
            let mut operands = operands;
            match command {
                // Without files, the programs and units of the package (`docs/spec/i18n.md` 1)
                I18nCommand::Extract | I18nCommand::Update if operands.is_empty() => {
                    match crate::manifest::package_programs_here() {
                        Some(programs) if !programs.is_empty() => operands = programs,
                        // An empty template would make every translated entry obsolete on
                        // `update`
                        Some(_) => {
                            return Err(usage_error(&format!(
                                "`i18n {name}` needs a program file: the package has no program \
                                 in `bin/` and no unit in `src/`"
                            )));
                        }
                        None => {
                            return Err(usage_error(&format!(
                                "`i18n {name}` needs at least one program file outside a package"
                            )));
                        }
                    }
                }
                I18nCommand::Init => {
                    let [tag] = operands.as_slice() else {
                        return Err(usage_error("`i18n init` takes exactly one language tag"));
                    };
                    if !is_language_tag(tag) {
                        return Err(usage_error(&format!(
                            "invalid language tag `{tag}`: expected letters, digits, `-` and `_`"
                        )));
                    }
                }
                _ => {}
            }
            Ok(Parsed {
                command: Command::I18n(I18nArgs {
                    command,
                    operands,
                    output: i18n_output.unwrap_or_else(|| {
                        format!("{}/messages.pot", crate::manifest::translations_dir_here())
                    }),
                    dir: i18n_dir.unwrap_or_else(crate::manifest::translations_dir_here),
                }),
                options: opts,
            })
        }
        "build" => {
            let mut operands = positional.into_iter().chain(rest);
            build.what = operands.next();
            if operands.next().is_some() {
                return Err(usage_error("`build` takes at most one program"));
            }
            if build.what.as_deref() == Some("-") {
                return Err(usage_error("`build` cannot read from stdin"));
            }
            // The bytecode is one for every target (`docs/spec/build.md` 2.4)
            if build.bytecode && build.target.is_some() {
                return Err(usage_error(
                    "`--target` cannot be used with `--emit bytecode`",
                ));
            }
            // The bytecode is not an executable to compress (`docs/spec/build.md` 7.1)
            if build.bytecode && build.compress {
                return Err(usage_error(
                    "`--compress` cannot be used with `--emit bytecode`",
                ));
            }
            if opts.variable_dump {
                // A release build has no values to show (`docs/spec/exceptions.md` 7.3)
                if !build.debug {
                    return Err(usage_error("`--variable-dump` needs `--debug`"));
                }
                // The browser has no environment variable to turn it on with
                if let Some(t) = build.target.as_deref().filter(|t| t.starts_with("web")) {
                    return Err(usage_error(&format!(
                        "`--variable-dump` cannot be used with `--target {t}`"
                    )));
                }
            }
            Ok(Parsed {
                command: Command::Build(Box::new(build)),
                options: opts,
            })
        }
        "licenses" => {
            let mut operands = positional.into_iter().chain(rest);
            licenses.file = operands.next();
            if operands.next().is_some() {
                return Err(usage_error("`licenses` takes at most one program"));
            }
            if licenses.file.as_deref() == Some("-") {
                return Err(usage_error("`licenses` cannot read from stdin"));
            }
            licenses.target = build.target;
            if licenses.target.is_some() && !licenses.include_toolchain {
                return Err(usage_error("`--target` needs `--include-toolchain`"));
            }
            Ok(Parsed {
                command: Command::Licenses(licenses),
                options: opts,
            })
        }
        "extensions" => {
            let operands: Vec<String> = positional.into_iter().chain(rest).collect();
            let Some((sub, inputs)) = operands.split_first() else {
                // Not those of `extensions pack`
                check_options_with(&given, cmd, |o| match o.scope {
                    Scope::Only(names) => names.contains(&cmd),
                    _ => belongs(o, cmd),
                })?;
                return Ok(Parsed {
                    command: Command::Extensions,
                    options: opts,
                });
            };
            if sub != "pack" {
                return Err(unknown_subcommand("extensions", sub));
            }
            *topic = Some("extensions pack".to_string());
            check_options(&given, "extensions pack")?;
            let args = PackArgs {
                inputs: inputs.to_vec(),
                output: i18n_output,
                name: init_name,
                version: pack_version,
                units: pack_units,
            };
            check_pack(&args)?;
            Ok(Parsed {
                command: Command::ExtensionsPack(args),
                options: opts,
            })
        }
        "task" => {
            if positional.len() > 1 {
                return Err(usage_error(
                    "`task` takes one task; pass its arguments after `--`",
                ));
            }
            let name = positional.into_iter().next();
            if name.is_none() && !rest.is_empty() {
                return Err(usage_error("the arguments after `--` need a task"));
            }
            Ok(Parsed {
                command: Command::Task {
                    #[cfg(not(target_os = "wasi"))]
                    name,
                    #[cfg(not(target_os = "wasi"))]
                    args: rest,
                },
                options: opts,
            })
        }
        "cache" => {
            let operands: Vec<String> = positional.into_iter().chain(rest).collect();
            Ok(Parsed {
                command: Command::Cache(cache_command(&operands, max_age, &given, topic)?),
                options: opts,
            })
        }
        "toolchain" => {
            let operands: Vec<String> = positional.into_iter().chain(rest).collect();
            Ok(Parsed {
                command: Command::Toolchain(toolchain_command(
                    &operands,
                    build.target,
                    max_age,
                    &given,
                    topic,
                )?),
                options: opts,
            })
        }
        other => Ok(Parsed {
            command: Command::Unavailable(other.to_string()),
            options: opts,
        }),
    }
}

/// The options of the package commands, gathered while parsing.
struct PackageOptions {
    member: Option<String>,
    add_path: Option<String>,
    add_source: Option<String>,
    add_git: Option<String>,
    add_ref: Option<(&'static str, String)>,
    init_name: Option<String>,
    init_template: Option<Template>,
    init_from: Option<String>,
    publish_to: Option<String>,
    dry_run: bool,
    yank: Option<(String, bool)>,
}

/// `puy add` / `remove` / `init` / `publish` with their operands (`docs/spec/packages.md` 9.5 to
/// 9.7).
fn package_command(cmd: &str, operands: Vec<String>, o: PackageOptions) -> Result<Command, String> {
    match cmd {
        "add" => {
            let [spec] = operands.as_slice() else {
                return Err(usage_error("`add` takes exactly one package"));
            };
            // The `@` of a range: not the first character, which starts `@owner/name`
            let (name, range) = match spec[1.min(spec.len())..].find('@') {
                Some(at) => (&spec[..at + 1], Some(spec[at + 2..].to_string())),
                None => (spec.as_str(), None),
            };
            if let Some(why) = crate::manifest::package_name_problem(name) {
                return Err(usage_error(&format!(
                    "invalid package name `{name}`: {why}"
                )));
            }
            if let Some(r) = &range
                && let Err(e) = crate::semver::parse_range(r)
            {
                return Err(usage_error(&format!(
                    "invalid version range `{r}`: {}",
                    e.message
                )));
            }
            let given: Vec<&str> = [
                o.add_path.as_ref().map(|_| "--path"),
                o.add_source.as_ref().map(|_| "--source"),
                o.add_git.as_ref().map(|_| "--git"),
            ]
            .into_iter()
            .flatten()
            .collect();
            if let [first, second, ..] = given[..] {
                return Err(usage_error(&format!(
                    "`{first}` and `{second}` cannot be combined"
                )));
            }
            if let (Some((r, _)), None) = (&o.add_ref, &o.add_git) {
                return Err(usage_error(&format!("`{r}` needs `--git`")));
            }
            let source = match (o.add_path, o.add_source, o.add_git) {
                (Some(p), _, _) => AddSource::Path(p),
                (_, Some(s), _) => AddSource::Named(s),
                (_, _, Some(url)) => AddSource::Git {
                    url,
                    reference: o.add_ref,
                },
                _ => AddSource::Default,
            };
            Ok(Command::Add(AddArgs {
                name: name.to_string(),
                range,
                source,
                member: o.member,
            }))
        }
        "remove" => {
            let [name] = operands.as_slice() else {
                return Err(usage_error("`remove` takes exactly one package"));
            };
            Ok(Command::Remove {
                name: name.clone(),
                member: o.member,
            })
        }
        "init" => {
            if operands.len() > 1 {
                return Err(usage_error("`init` takes at most one directory"));
            }
            if o.init_from.is_some() && o.init_template.is_some() {
                return Err(usage_error("`--from` and `--template` cannot be combined"));
            }
            if let Some(n) = &o.init_name
                && let Some(why) = crate::manifest::package_name_problem(n)
            {
                return Err(usage_error(&format!("invalid package name `{n}`: {why}")));
            }
            Ok(Command::Init(InitArgs {
                dir: operands.into_iter().next(),
                name: o.init_name,
                template: o.init_template.unwrap_or(Template::Cli),
                from: o.init_from,
            }))
        }
        _ => {
            if !operands.is_empty() {
                return Err(usage_error("`publish` takes no arguments"));
            }
            let Some(to) = o.publish_to else {
                return Err(usage_error("`publish` needs `--to <repository>`"));
            };
            if o.dry_run && o.yank.is_some() {
                return Err(usage_error(
                    "`--dry-run` cannot be combined with `--yank` or `--unyank`",
                ));
            }
            Ok(Command::Publish(PublishArgs {
                to,
                dry_run: o.dry_run,
                yank: o.yank,
            }))
        }
    }
}

/// Checks the arguments of `puy extensions pack`.
fn check_pack(args: &PackArgs) -> Result<(), String> {
    if args.inputs.is_empty() {
        return Err(usage_error(
            "`extensions pack` needs a shared library or a package (`.puyext`)",
        ));
    }
    if let Some(n) = args
        .name
        .as_ref()
        .filter(|n| !crate::manifest::is_crate_name(n))
    {
        return Err(usage_error(&format!(
            "invalid value `{n}` for `--name`: expected 1 to 64 ASCII letters, digits, `-` and \
             `_`, starting with a letter"
        )));
    }
    if let Some(v) = args
        .version
        .as_ref()
        .filter(|v| crate::manifest::Version::parse(v).is_none())
    {
        return Err(usage_error(&format!(
            "invalid value `{v}` for `--version`: expected a version such as `1.2.0`"
        )));
    }
    let library = args.inputs.iter().find(|i| !crate::prebuilt::is_package(i));
    if let Some(library) = library
        && (args.name.is_none() || args.version.is_none())
    {
        return Err(usage_error(&format!(
            "the library `{library}` needs `--name` and `--version`"
        )));
    }
    Ok(())
}

/// The usage error of a value of `--target` that names no target.
fn invalid_target(v: &str) -> String {
    usage_error(&format!(
        "invalid value `{v}` for `--target`: expected {}",
        TARGETS
            .iter()
            .map(|t| format!("`{t}`"))
            .collect::<Vec<_>>()
            .join(", ")
    ))
}

/// `puy toolchain install [version|latest] [--target <target|all>]` / `list` /
/// `remove <version>...` / `prune [--max-age <days>]` (`docs/spec/build.md` 8.7).
fn toolchain_command(
    operands: &[String],
    target: Option<String>,
    max_age: Option<String>,
    given: &[&str],
    topic: &mut Option<String>,
) -> Result<ToolchainCommand, String> {
    let (name, rest) = match operands {
        [] => {
            return Err(usage_error(
                "`toolchain` needs `install`, `list`, `remove` or `prune`",
            ));
        }
        [name, rest @ ..] => (name.as_str(), rest),
    };
    if !matches!(name, "install" | "list" | "remove" | "prune") {
        return Err(unknown_subcommand("toolchain", name));
    }
    *topic = Some(format!("toolchain {name}"));
    check_options(given, &format!("toolchain {name}"))?;
    if name == "list" {
        return match rest {
            [] => Ok(ToolchainCommand::List),
            _ => Err(usage_error("`toolchain list` takes no arguments")),
        };
    }
    if name == "prune" {
        return match rest {
            [] => Ok(ToolchainCommand::Prune {
                max_age: max_age.as_deref().map(days_given).transpose()?,
            }),
            _ => Err(usage_error("`toolchain prune` takes no arguments")),
        };
    }
    if name == "remove" {
        if rest.is_empty() {
            return Err(usage_error("`toolchain remove` needs a version"));
        }
        let version = |text: &String| {
            crate::manifest::Version::parse(text).ok_or_else(|| {
                usage_error(&format!(
                    "invalid version `{text}`: expected a version (`0.4.0`)"
                ))
            })
        };
        return Ok(ToolchainCommand::Remove {
            versions: rest.iter().map(version).collect::<Result<_, _>>()?,
        });
    }
    let version = match rest {
        [] => None,
        [text] if text == "latest" => Some(Wanted::Latest),
        [text] => match crate::manifest::Version::parse(text) {
            Some(version) => Some(Wanted::Version(version)),
            None => {
                return Err(usage_error(&format!(
                    "invalid version `{text}`: expected a version (`0.4.0`) or `latest`"
                )));
            }
        },
        _ => return Err(usage_error("`toolchain install` takes one version")),
    };
    if version.is_none() && target.is_none() {
        return Err(usage_error(
            "`toolchain install` needs a version (or `latest`), or `--target <target>` \
             (`all` for every target)",
        ));
    }
    Ok(ToolchainCommand::Install { version, target })
}

/// `puy cache clean` / `prune [--max-age <days>]` / `info` (`docs/spec/packages.md` 9.9).
fn cache_command(
    operands: &[String],
    max_age: Option<String>,
    given: &[&str],
    topic: &mut Option<String>,
) -> Result<CacheCommand, String> {
    let (name, rest) = match operands {
        [] => {
            return Err(usage_error("`cache` needs `clean`, `prune` or `info`"));
        }
        [name, rest @ ..] => (name.as_str(), rest),
    };
    let command = match name {
        "clean" => CacheCommand::Clean,
        "prune" => CacheCommand::Prune { max_age: None },
        "info" => CacheCommand::Info,
        _ => return Err(unknown_subcommand("cache", name)),
    };
    *topic = Some(format!("cache {name}"));
    check_options(given, &format!("cache {name}"))?;
    if !rest.is_empty() {
        return Err(usage_error(&format!("`cache {name}` takes no arguments")));
    }
    match (command, max_age) {
        (_, None) => Ok(command),
        (CacheCommand::Prune { .. }, Some(v)) => Ok(CacheCommand::Prune {
            max_age: Some(days_given(&v)?),
        }),
        (_, Some(_)) => unreachable!("`--max-age` belongs to `cache prune` only"),
    }
}

/// The value of `--max-age`.
fn days_given(v: &str) -> Result<u64, String> {
    match v.parse::<u64>() {
        Ok(days) if days > 0 && v.bytes().all(|b| b.is_ascii_digit()) => Ok(days),
        _ => Err(usage_error(&format!(
            "invalid value `{v}` for `--max-age`: expected a whole number of days, 1 or more"
        ))),
    }
}

/// A language tag of `puy i18n init`: ASCII letters, digits, `-` and `_`, starting with a letter
/// (the name of the `.po` file; `docs/spec/i18n.md` 4).
fn is_language_tag(tag: &str) -> bool {
    tag.starts_with(|c: char| c.is_ascii_alphabetic())
        && tag
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// A port: decimal digits only, 0 to 65535, no leading zero (the rule of `TIPEndPoint.Parse`;
/// `docs/spec/stdlib/Puy.Net.Sockets/README.md` 4).
fn parse_port(v: &str) -> Option<u16> {
    let digits = !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit());
    if !digits || (v.len() > 1 && v.starts_with('0')) {
        return None;
    }
    v.parse().ok()
}

fn next_value(argv: &[OsString], i: &mut usize, name: &str) -> Result<String, String> {
    if *i >= argv.len() {
        return Err(usage_error(&format!("`{name}` needs a value")));
    }
    let v = to_str(&argv[*i])?;
    *i += 1;
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every command an option names is in the table: otherwise no help would list the option and
    // no command would accept it.
    #[test]
    fn option_commands_are_in_the_table() {
        for o in OPTIONS {
            if let Scope::Only(names) = o.scope {
                for n in names {
                    assert!(command_spec(n).is_some(), "{} names `{n}`", o.long);
                }
            }
        }
    }

    // An option given twice in one help would be ambiguous: each command lists a long name once.
    #[test]
    fn each_help_lists_an_option_once() {
        for c in COMMANDS {
            let text = help(Some(c));
            for o in OPTIONS {
                let row = format!("  {} ", o.long);
                let with_short = o.short.map(|s| format!("  {s}, {} ", o.long));
                let count =
                    text.matches(&row).count() + with_short.map_or(0, |r| text.matches(&r).count());
                assert!(count <= 1, "{} in the help of `{}`", o.long, c.name);
            }
        }
    }
}
