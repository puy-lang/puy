//! The runtime information written out of the program (`docs/spec/stdlib/Puy.Runtime/README.md`
//! 5.6; `docs/design/logging.md` 7.3): `PUY_RUNTIME_INFO` / `puy run --runtime-info` say when
//! (at the start, at the end or both), `PUY_RUNTIME_INFO_FILE` where (a file opened to
//! overwrite, else standard error). Each output is the line of `TRuntime.SnapshotJson`.

use std::ffi::OsStr;
use std::io::Write;

/// The environment variable that asks for the runtime information.
pub const RUNTIME_INFO_VAR: &str = "PUY_RUNTIME_INFO";
/// The environment variable of the file the runtime information is written to.
pub const RUNTIME_INFO_FILE_VAR: &str = "PUY_RUNTIME_INFO_FILE";

/// When the runtime information is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeInfoWhen {
    Startup,
    Exit,
    Both,
}

impl RuntimeInfoWhen {
    /// `startup` / `exit` / `both` (the same for the argument and the variable).
    pub fn parse(v: &str) -> Option<RuntimeInfoWhen> {
        Some(match v {
            "startup" => RuntimeInfoWhen::Startup,
            "exit" => RuntimeInfoWhen::Exit,
            "both" => RuntimeInfoWhen::Both,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            RuntimeInfoWhen::Startup => "startup",
            RuntimeInfoWhen::Exit => "exit",
            RuntimeInfoWhen::Both => "both",
        }
    }

    fn at_startup(self) -> bool {
        matches!(self, RuntimeInfoWhen::Startup | RuntimeInfoWhen::Both)
    }

    fn at_exit(self) -> bool {
        matches!(self, RuntimeInfoWhen::Exit | RuntimeInfoWhen::Both)
    }
}

/// The value of `PUY_RUNTIME_INFO`; any other value than `startup`, `exit` or `both` is the
/// message of F0006.
pub fn runtime_info_when_from(v: &OsStr) -> Result<RuntimeInfoWhen, String> {
    v.to_str().and_then(RuntimeInfoWhen::parse).ok_or_else(|| {
        crate::settings::invalid_setting(
            RUNTIME_INFO_VAR,
            format!(
                "expected `startup`, `exit` or `both`, found `{}`",
                v.to_string_lossy()
            ),
        )
    })
}

/// Where and when the runtime information goes, read when the runtime started.
#[derive(Debug)]
pub struct RuntimeInfoOutput {
    when: RuntimeInfoWhen,
    /// `None`: standard error.
    file: Option<std::fs::File>,
    /// The file still has what it had before this run: it is emptied at the first line, so that
    /// a run that ends before the program starts (a compile error) leaves it as it was.
    file_untouched: bool,
    /// The line of the end, written by [`RuntimeInfoOutput::write_exit`] after the reports of the
    /// end of the program.
    exit: Option<String>,
}

/// Opens the file `path` to write, made if missing. It keeps what it has: the caller empties it
/// before it writes. `Err`: it cannot be opened (the reason).
pub(crate) fn open_to_overwrite(path: &OsStr) -> Result<std::fs::File, String> {
    std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|e| format!("cannot open `{}`: {e}", path.to_string_lossy()))
}

impl RuntimeInfoOutput {
    /// Opens the output: the file `path` (created if missing, emptied at the first line) or
    /// standard error. `Err`: the file cannot be opened to write (the reason).
    pub fn open(when: RuntimeInfoWhen, path: Option<&OsStr>) -> Result<RuntimeInfoOutput, String> {
        let file = match path {
            Some(path) => Some(open_to_overwrite(path)?),
            None => None,
        };
        Ok(RuntimeInfoOutput {
            when,
            file_untouched: file.is_some(),
            file,
            exit: None,
        })
    }

    pub fn at_startup(&self) -> bool {
        self.when.at_startup()
    }

    pub fn at_exit(&self) -> bool {
        self.when.at_exit()
    }

    /// Writes the line of the start, `json`.
    pub fn write_startup(&mut self, json: &str) {
        self.write(json);
    }

    /// Keeps the line of the end, `json`, until [`RuntimeInfoOutput::write_exit`].
    pub fn set_exit(&mut self, json: String) {
        self.exit = Some(json);
    }

    /// Writes the line of the end, if one was kept.
    pub fn write_exit(&mut self) {
        if let Some(json) = self.exit.take() {
            self.write(&json);
        }
    }

    /// Writes `json` and a line feed whole. A failure is not reported: the information is for
    /// watching the program, which has ended or goes on regardless.
    fn write(&mut self, json: &str) {
        let mut line = String::with_capacity(json.len() + 1);
        line.push_str(json);
        line.push('\n');
        match &mut self.file {
            Some(file) => {
                let emptied = if std::mem::take(&mut self.file_untouched) {
                    file.set_len(0)
                } else {
                    Ok(())
                };
                let _ = emptied
                    .and_then(|_| file.write_all(line.as_bytes()))
                    .and_then(|_| file.flush());
            }
            None => {
                let _ = crate::log::write_stderr_beside_records(line.as_bytes());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The three values are read alike from the argument and the variable; any other value of the
    // variable is F0006, naming it.
    #[test]
    fn values_of_the_setting() {
        for (idx, when) in [
            RuntimeInfoWhen::Startup,
            RuntimeInfoWhen::Exit,
            RuntimeInfoWhen::Both,
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(RuntimeInfoWhen::parse(when.name()), Some(when), "{idx}");
        }
        assert_eq!(
            runtime_info_when_from(OsStr::new("Startup")).unwrap_err(),
            "invalid runtime setting `PUY_RUNTIME_INFO`: expected `startup`, `exit` or `both`, found `Startup`"
        );
    }
}
