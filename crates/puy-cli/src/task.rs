//! `puy task` (`docs/spec/packages.md` 8.4): runs a task of `[tasks]`, after the tasks it depends
//! on, each command as a process of its own without a shell.

use crate::args::{Format, Options};
use crate::manifest::{self, Task};
use crate::output;
use puy_core::diagnostics::json::JsonWriter;
use puy_core::diagnostics::{Diagnostic, codes::similar_name};
use puy_core::source::{SourceFile, SourceMap};

/// The tasks a command can run, from where it runs: those of the package (or the member) around
/// the working directory, then those of the root of its workspace that it does not define, each
/// with the directory its `dir` starts from (`docs/spec/packages.md` 8.4).
struct Defined {
    /// What `puy task <name>` and the list see: the member's tasks, then the root's it does not
    /// shadow
    shown: Vec<(Task, String, &'static str)>,
    /// Every task of each `puy.toml`, for `depends`: a task of the root may depend on one that a
    /// member's task of the same name shadows
    all: Vec<(Task, String, &'static str)>,
}

impl Defined {
    fn get(&self, name: &str) -> Option<&(Task, String, &'static str)> {
        self.shown.iter().find(|(t, _, _)| t.name == name)
    }

    /// The task `name` of the same `puy.toml` as `from` (`depends` names those).
    fn sibling(&self, from: &str, name: &str) -> &(Task, String, &'static str) {
        self.all
            .iter()
            .find(|(t, dir, _)| t.name == name && dir == from)
            .expect("`depends` names a task of its `puy.toml` (checked when it is read)")
    }
}

/// `puy task [<name>] [-- <args>...]`. Returns the exit code.
pub fn task(name: Option<&str>, args: &[String], opts: &Options) -> u8 {
    let Some(loaded) = manifest::load_package() else {
        eprintln!(
            "{}",
            crate::args::usage_text(Some("task"), "no package (`puy.toml`) was found")
        );
        return 2;
    };
    // The errors of `puy.toml` (a cycle of `depends` among them) stop before anything runs
    if loaded.diagnostics.iter().any(Diagnostic::is_error) {
        let mut sources = SourceMap::new();
        for (shown, bytes) in &loaded.files {
            sources.add(SourceFile::new(shown.clone(), bytes.clone()));
        }
        output::emit_diagnostics(&loaded.diagnostics, &sources, opts, false, None);
        return 1;
    }
    let here = loaded.files[0]
        .0
        .strip_suffix("puy.toml")
        .unwrap_or("")
        .to_string();
    let mut defined = Defined {
        shown: Vec::new(),
        all: Vec::new(),
    };
    let own = loaded
        .manifest
        .as_ref()
        .map(|m| m.tasks.clone())
        .unwrap_or_default();
    let at_root = loaded.at_workspace_root();
    for t in own {
        let from = if at_root { "workspace" } else { "package" };
        defined.all.push((t.clone(), here.clone(), from));
        defined.shown.push((t, here.clone(), from));
    }
    if let Some(ws) = loaded.workspace.as_ref().filter(|w| w.member.is_some()) {
        for t in &ws.tasks {
            let entry = (t.clone(), ws.root.clone(), "workspace");
            if defined.get(&t.name).is_none() {
                defined.shown.push(entry.clone());
            }
            defined.all.push(entry);
        }
    }
    let Some(name) = name else {
        list(&defined, opts);
        return 0;
    };
    let Some(first) = defined.get(name) else {
        let mut message = format!("there is no task `{name}` in `[tasks]`");
        let names: Vec<&str> = defined
            .shown
            .iter()
            .map(|(t, _, _)| t.name.as_str())
            .collect();
        if let Some(s) = similar_name(name, names.iter().copied()) {
            message.push_str(&format!("; a task with a similar name is `{s}`"));
        }
        eprintln!("{}", crate::args::usage_text(Some("task"), &message));
        return 2;
    };
    // The tasks it depends on first, depth first, each once (`docs/spec/packages.md` 8.4)
    let mut order: Vec<(Task, String)> = Vec::new();
    visit(&defined, first, &mut order);
    let last = order.len() - 1;
    for (k, (t, dir)) in order.iter().enumerate() {
        let commands = t.commands.len();
        for (j, command) in t.commands.iter().enumerate() {
            let mut command = command.clone();
            // The arguments after `--` go at the end of the last command of the task named
            if k == last && j + 1 == commands {
                command.extend(args.iter().cloned());
            }
            let code = run(t, dir, &command, opts);
            if code != 0 {
                return code;
            }
        }
    }
    0
}

/// Puts the tasks `task` depends on, then `task`, in `order` (each once; `puy.toml` has no
/// cycle).
fn visit(defined: &Defined, task: &(Task, String, &'static str), order: &mut Vec<(Task, String)>) {
    let (t, dir, _) = task;
    if order.iter().any(|(o, d)| o.name == t.name && d == dir) {
        return;
    }
    for dep in &t.depends {
        visit(defined, defined.sibling(dir, dep), order);
    }
    order.push((t.clone(), dir.clone()));
}

/// Runs one command of the task `t`, whose `puy.toml` is in `dir` (from the working directory):
/// `puy` is this puy, another program is found in `PATH`. Its exit code (1 when it cannot be
/// started or ends by a signal).
fn run(t: &Task, dir: &str, command: &[String], opts: &Options) -> u8 {
    if opts.format == Format::Text {
        eprintln!("task `{}`: {}", t.name, command.join(" "));
    }
    let program = if command[0] == "puy" {
        std::env::current_exe().unwrap_or_else(|_| "puy".into())
    } else {
        command[0].clone().into()
    };
    let cwd = {
        let base = if dir.is_empty() { "." } else { dir };
        match &t.dir {
            Some(d) => std::path::Path::new(base).join(d),
            None => std::path::PathBuf::from(base),
        }
    };
    let status = std::process::Command::new(&program)
        .args(&command[1..])
        .current_dir(&cwd)
        .envs(t.env.iter().map(|(k, v)| (k, v)))
        .status();
    match status {
        Ok(s) => match s.code() {
            Some(0) => 0,
            Some(c) => u8::try_from(c).ok().filter(|c| *c != 0).unwrap_or(1),
            None => 1,
        },
        Err(e) => {
            eprintln!(
                "error: cannot start `{}` of the task `{}`: {}",
                command[0],
                t.name,
                puy_host::HostError::from_io(&e).fixed_text()
            );
            1
        }
    }
}

/// `puy task` without a name: the tasks, a line for each (text), or `puy.task/1`.
fn list(defined: &Defined, opts: &Options) {
    if opts.format == Format::Text {
        for (t, _, from) in &defined.shown {
            let commands: Vec<String> = t.commands.iter().map(|c| c.join(" ")).collect();
            let place = if *from == "workspace" {
                " (workspace)"
            } else {
                ""
            };
            println!("{}{place}: {}", t.name, commands.join("; "));
        }
        return;
    }
    let mut w = JsonWriter::new();
    w.begin_object();
    w.field_string("schema", "puy.task/1");
    w.field_array("tasks");
    for (t, _, from) in &defined.shown {
        w.begin_object();
        w.field_string("name", &t.name);
        w.field_string("from", from);
        w.field_array("commands");
        for c in &t.commands {
            w.begin_array();
            for word in c {
                w.string(word);
            }
            w.end_array();
        }
        w.end_array().end_field();
        w.field_array("depends");
        for d in &t.depends {
            w.string(d);
        }
        w.end_array().end_field();
        w.field_opt_string("dir", t.dir.as_deref());
        w.end_object();
    }
    w.end_array().end_field();
    w.end_object();
    println!("{}", w.finish());
}
