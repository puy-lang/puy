//! Argument parsing (`docs/spec/diagnostics.md` 10.1, 10.6; requirements §9.3).
//!
//! For `run`, shebang, and `-e`, `puy`'s own options go before the file, `-`, or `-e`; everything
//! after that is program arguments.
//! For `check` / `fix` / `explain`, options may also follow the operands.

use std::ffi::OsString;

pub const USAGE: &str = "\
Usage: puy <command> [options] [args]
       puy [options] <file> [args...]        (same as `puy run`)
       puy [options] -e '<statements>' [args...]

Commands:
  run <file|-> [args...]   Compile and run a program (`-` reads the source from stdin)
  check <file|->           Type-check only (`--dump tokens|cst|hir|ir|bytecode` prints a stage)
  fix <file>               Apply safe fixes to the file
  test [paths...]          Run the tests of the package (or the test files given)
  serve [directory]        Serve a directory over HTTP or HTTPS (default: the current directory)
  i18n extract <files...>  Write the texts to translate to a template (`locales/messages.pot`)
  i18n update <files...>   Extract and merge the template into each translation (`locales/*.po`)
  i18n init <language>     Make a translation (`locales/<language>.po`) from the template
  i18n check [files...]    Check the translations against the template
  explain <code>           Explain an error code

Options:
  --format text|json       Output format for diagnostics and test reports (default: text)
  --color auto|always|never
  --define NAME            Define a conditional symbol (repeatable)
  --stdout-buffering auto|line|full|none
  --log-level LEVELS       Lowest level of the log (`info`, or `warn,server=debug`)
  --log-format text|json   Form of the records of the log (default: text, json with --format json)
  --log-output OUTPUT      Where the log goes: stderr (default), stdout or a file to append to
  --runtime-info=WHEN      `run`: write the runtime information at startup, exit or both
  --keep-line-endings      `fix`: keep the file's line endings
  --filter TEXT            `test`: run the tests whose names contain TEXT (repeatable)
  --exact                  `test`: `--filter` matches whole names
  --seed N                 `test`: the seed of the run (an Int64)
  --timeout SECONDS        `test`: time limit of each test (default 60; 0 for none)
  -j, --jobs N             `test`: number of test workers (default: available parallelism)
  --shuffle                `test`: shuffle execution order using the run seed
  --show-output            `test`: print the output of every test
  --junit FILE             `test`: write a JUnit XML report to FILE
  --update                 `test`: write the snapshots that differ or are missing
  --port N                 `serve`: the port to listen on (default 8000; 0 lets the OS choose)
  --bind ADDRESS           `serve`: the IP address to bind (default 127.0.0.1; 0.0.0.0 or :: for all)
  --no-listing             `serve`: answer 404 for a directory without index.html
  --tls-cert FILE          `serve`: serve HTTPS with the certificate chain in FILE (PEM)
  --tls-key FILE           `serve`: the private key of `--tls-cert` (PEM)
  -o, --output FILE        `i18n extract`: the template to write (default locales/messages.pot)
  --dir DIRECTORY          `i18n update|init|check`: the translations (default locales)
  -V, --version            Print the version
  -h, --help               Print this help
";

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
    pub keep_line_endings: bool,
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
            keep_line_endings: false,
        }
    }
}

pub enum Command {
    Help,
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
    Explain {
        code: String,
    },
    Test(TestArgs),
    Serve(ServeArgs),
    I18n(I18nArgs),
    /// Subcommands for M5 and later.
    Unavailable(String),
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
    /// `--update`: the snapshots that differ or are missing are written (`docs/spec/test.md` 12).
    pub update: bool,
}

/// The arguments of `puy serve` (`docs/spec/serve.md` 1).
#[derive(Debug, Clone)]
pub struct ServeArgs {
    pub directory: String,
    pub bind: std::net::IpAddr,
    pub port: u16,
    pub listing: bool,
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

/// The value of `--runtime-info` (the same as `PUY_RUNTIME_INFO`).
fn runtime_info_when(v: &str) -> Result<crate::runtime::RuntimeInfoWhen, String> {
    crate::runtime::RuntimeInfoWhen::parse(v).ok_or_else(|| {
        usage_error(&format!(
            "invalid value `{v}` for `--runtime-info`: expected `startup`, `exit` or `both`"
        ))
    })
}

fn usage_error(msg: &str) -> String {
    format!("error: {msg}\n\n{USAGE}")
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

pub fn parse(argv: &[OsString]) -> Result<Parsed, String> {
    let mut opts = Options::default();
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
    // The options of `test`, to refuse them with another command
    let mut test_option: Option<&'static str> = None;
    let mut serve = ServeArgs {
        directory: ".".to_string(),
        bind: std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
        port: 8000,
        listing: true,
        tls: None,
    };
    // The options of `serve`, likewise
    let mut serve_option: Option<&'static str> = None;
    let mut tls_cert: Option<String> = None;
    let mut tls_key: Option<String> = None;
    // `-o` and `--dir` of `i18n`
    let mut i18n_output: Option<String> = None;
    let mut i18n_dir: Option<String> = None;
    while i < argv.len() {
        let a = to_str(&argv[i])?;
        i += 1;
        match a.as_str() {
            "-h" | "--help" | "help" if command.is_none() && positional.is_empty() => {
                return Ok(Parsed {
                    command: Command::Help,
                    options: opts,
                });
            }
            "-V" | "--version" if command.is_none() && positional.is_empty() => {
                return Ok(Parsed {
                    command: Command::Version,
                    options: opts,
                });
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
            "--keep-line-endings" => opts.keep_line_endings = true,
            "--filter" => {
                test.filters.push(next_value(argv, &mut i, "--filter")?);
                test_option.get_or_insert("--filter");
            }
            "--exact" => {
                test.exact = true;
                test_option.get_or_insert("--exact");
            }
            "--show-output" => {
                test.show_output = true;
                test_option.get_or_insert("--show-output");
            }
            "--update" => {
                test.update = true;
                test_option.get_or_insert("--update");
            }
            "--junit" => {
                let path = next_value(argv, &mut i, "--junit")?;
                if path.is_empty() || path.starts_with("--") {
                    return Err(usage_error("`--junit` needs a file name"));
                }
                test.junit = Some(path);
                test_option.get_or_insert("--junit");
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
                test_option.get_or_insert("--seed");
            }
            "--timeout" => {
                let v = next_value(argv, &mut i, "--timeout")?;
                test.timeout = v.parse::<u64>().map_err(|_| {
                    usage_error(&format!(
                        "invalid value `{v}` for `--timeout`: expected a number of seconds (0 for no limit)"
                    ))
                })?;
                test_option.get_or_insert("--timeout");
            }
            "--jobs" | "-j" => {
                let v = next_value(argv, &mut i, "--jobs")?;
                test.jobs = Some(v.parse::<usize>().ok().filter(|&n| n > 0).ok_or_else(|| {
                    usage_error(&format!("`--jobs` expects a positive integer, found `{v}`"))
                })?);
                test_option.get_or_insert("--jobs");
            }
            "--shuffle" => {
                test.shuffle = true;
                test_option.get_or_insert("--shuffle");
            }
            "--port" => {
                let v = next_value(argv, &mut i, "--port")?;
                serve.port = parse_port(&v).ok_or_else(|| {
                    usage_error(&format!(
                        "invalid value `{v}` for `--port`: expected a number from 0 to 65535"
                    ))
                })?;
                serve_option.get_or_insert("--port");
            }
            "--bind" => {
                let v = next_value(argv, &mut i, "--bind")?;
                serve.bind = v.parse().map_err(|_| {
                    usage_error(&format!(
                        "invalid value `{v}` for `--bind`: expected an IPv4 or IPv6 address"
                    ))
                })?;
                serve_option.get_or_insert("--bind");
            }
            "--no-listing" => {
                serve.listing = false;
                serve_option.get_or_insert("--no-listing");
            }
            "--tls-cert" => {
                tls_cert = Some(next_value(argv, &mut i, "--tls-cert")?);
                serve_option.get_or_insert("--tls-cert");
            }
            "--tls-key" => {
                tls_key = Some(next_value(argv, &mut i, "--tls-key")?);
                serve_option.get_or_insert("--tls-key");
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
                if command.is_none()
                    && matches!(
                        s,
                        "run"
                            | "check"
                            | "fix"
                            | "explain"
                            | "build"
                            | "test"
                            | "fmt"
                            | "init"
                            | "add"
                            | "remove"
                            | "sync"
                            | "toolchain"
                            | "bench"
                            | "serve"
                            | "i18n"
                    )
                {
                    command = Some(s.to_string());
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
    let cmd = command.as_deref().unwrap_or("run");
    if cmd != "test"
        && let Some(o) = test_option
    {
        return Err(usage_error(&format!("`{o}` is only available with `test`")));
    }
    if cmd != "serve"
        && let Some(o) = serve_option
    {
        return Err(usage_error(&format!(
            "`{o}` is only available with `serve`"
        )));
    }
    if cmd != "run" && opts.runtime_info.is_some() {
        return Err(usage_error("`--runtime-info` is only available with `run`"));
    }
    // The WASI runtime does not write the runtime information
    if cfg!(target_os = "wasi") && opts.runtime_info.is_some() {
        return Err(usage_error(
            "`--runtime-info` is not available on this target",
        ));
    }
    if cmd != "i18n" {
        if i18n_output.is_some() {
            return Err(usage_error(
                "`--output` is only available with `i18n extract`",
            ));
        }
        if i18n_dir.is_some() {
            return Err(usage_error("`--dir` is only available with `i18n`"));
        }
    }
    if let Some(stmts) = eval {
        if command.is_some() || !positional.is_empty() {
            return Err(usage_error(
                "`-e` cannot be combined with a command or a file",
            ));
        }
        if dump.is_some() {
            return Err(usage_error("`--dump` cannot be used with `-e`"));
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
            if dump.is_some() {
                return Err(usage_error("`--dump` is only available with `check`"));
            }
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
            if dump.is_some() {
                return Err(usage_error("`--dump` cannot be used with `fix`"));
            }
            Ok(Parsed {
                command: Command::Fix { file: target },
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
        "test" => {
            if dump.is_some() {
                return Err(usage_error("`--dump` cannot be used with `test`"));
            }
            test.paths = positional.into_iter().chain(rest).collect();
            Ok(Parsed {
                command: Command::Test(test),
                options: opts,
            })
        }
        "serve" => {
            if dump.is_some() {
                return Err(usage_error("`--dump` cannot be used with `serve`"));
            }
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
            if dump.is_some() {
                return Err(usage_error("`--dump` cannot be used with `i18n`"));
            }
            let mut operands = positional.into_iter().chain(rest);
            let command = match operands.next().as_deref() {
                Some("extract") => I18nCommand::Extract,
                Some("update") => I18nCommand::Update,
                Some("init") => I18nCommand::Init,
                Some("check") => I18nCommand::Check,
                Some(other) => {
                    return Err(usage_error(&format!(
                        "unknown `i18n` command `{other}`: expected `extract`, `update`, `init` or `check`"
                    )));
                }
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
            if command != I18nCommand::Extract && i18n_output.is_some() {
                return Err(usage_error(
                    "`--output` is only available with `i18n extract`",
                ));
            }
            if command == I18nCommand::Extract && i18n_dir.is_some() {
                return Err(usage_error(
                    "`--dir` is not available with `i18n extract`; use `--output`",
                ));
            }
            if operands.iter().any(|o| o == "-") {
                return Err(usage_error("`i18n` cannot read from stdin"));
            }
            match command {
                I18nCommand::Extract | I18nCommand::Update if operands.is_empty() => {
                    return Err(usage_error(&format!(
                        "`i18n {name}` needs at least one program file"
                    )));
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
                    output: i18n_output.unwrap_or_else(|| "locales/messages.pot".to_string()),
                    dir: i18n_dir.unwrap_or_else(|| "locales".to_string()),
                }),
                options: opts,
            })
        }
        other => Ok(Parsed {
            command: Command::Unavailable(other.to_string()),
            options: opts,
        }),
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
