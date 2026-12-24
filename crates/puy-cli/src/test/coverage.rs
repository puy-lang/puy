//! The coverage of `puy test --coverage` (`docs/spec/test.md` 16): what is counted, and the text,
//! the JSON and the LCOV reports.

use std::fmt::Write;

use puy_core::coverage::{CoverageMap, FileCoverage};
use puy_core::diagnostics::json::JsonWriter;
use puy_core::driver::{CompileOptions, CompileOutput, compile_unused_units};
use puy_core::source::SourceProvider;
use puy_core::vm::ProbeCounts;

use super::plural;

/// What the run measures: the units the tests use, in the module of the tests, and the others of
/// the package, compiled apart and never run.
#[derive(Default)]
pub(super) struct Measured(CoverageMap);

impl Measured {
    /// The measured units of the module of the tests (`map`) and the other units under `src/` of
    /// the package at `prefix`. `Err`: these do not compile.
    pub(super) fn new(
        mut map: CoverageMap,
        prefix: Option<&str>,
        provider: &mut dyn SourceProvider,
        co: &CompileOptions,
    ) -> Result<Self, Box<CompileOutput>> {
        // Without a package (or with a script's metadata only) there are no other units
        let package = co.package.as_ref().is_some_and(|p| !p.script);
        let compiled = prefix
            .filter(|_| package)
            .and_then(|prefix| compile_unused_units(&map.files, prefix, provider, co));
        if let Some(mut out) = compiled {
            match out.coverage.take() {
                Some(unused) => map.add_not_run(unused),
                None => return Err(Box::new(out)),
            }
        }
        Ok(Self(map))
    }

    /// Whether the probes count the instructions of each of the `funcs` functions of the module.
    pub(super) fn functions(&self, funcs: usize) -> Vec<bool> {
        self.0.functions(funcs)
    }

    /// The report of the tests that counted `counts`. `lost`: how many of them left something
    /// running, whose counts are not in it.
    pub(super) fn report(&self, counts: &ProbeCounts, lost: usize) -> Coverage {
        let mut files = self.0.report(&counts.calls, &counts.words);
        files.sort_by(|a, b| a.path.cmp(&b.path));
        let uninstantiated = &self.0.uninstantiated;
        let mut generic: Vec<String> = uninstantiated.iter().map(|r| r.name.clone()).collect();
        generic.sort();
        Coverage {
            files,
            generic,
            lost,
        }
    }
}

/// The coverage of a run.
pub(super) struct Coverage {
    /// In the order of their paths.
    files: Vec<FileCoverage>,
    /// The generic routines never instantiated, in the order of their names.
    generic: Vec<String>,
    /// How many tests left something running: what it ran is not counted.
    lost: usize,
}

impl Coverage {
    /// The number of lines, and of those that ran.
    fn totals(&self) -> (usize, usize) {
        self.files.iter().fold((0, 0), |(lines, run), f| {
            (lines + f.lines.len(), run + f.lines_run())
        })
    }

    pub(super) fn print_text(&self) {
        print!("{}", self.text());
    }

    /// The table after the summary of the tests.
    fn text(&self) -> String {
        let mut out = String::from("\n");
        let (lines, run) = self.totals();
        match percent(run, lines) {
            Some(p) => writeln!(out, "coverage: {p}% of lines ({run} of {lines})"),
            None => writeln!(out, "coverage: no lines to measure"),
        }
        .unwrap();
        let shown = || self.files.iter().filter(|f| !f.lines.is_empty());
        let width = shown().map(|f| f.path.chars().count()).max().unwrap_or(0);
        let ratio = |f: &FileCoverage| format!("{}/{}", f.lines_run(), f.lines.len());
        let ratio_width = shown().map(|f| ratio(f).len()).max().unwrap_or(0);
        for f in shown() {
            let p = percent(f.lines_run(), f.lines.len()).unwrap_or_default();
            let mut row = format!("  {:<width$}  {p:>5}%  {:<ratio_width$}", f.path, ratio(f));
            let ranges: Vec<String> = f
                .not_run()
                .into_iter()
                .map(|(a, b)| {
                    if a == b {
                        a.to_string()
                    } else {
                        format!("{a}-{b}")
                    }
                })
                .collect();
            if !ranges.is_empty() {
                write!(row, "  not run: {}", ranges.join(", ")).unwrap();
            }
            writeln!(out, "{}", row.trim_end()).unwrap();
        }
        let n = self.generic.len();
        if n > 0 {
            writeln!(
                out,
                "  not counted: {n} generic routine{} never instantiated",
                plural(n)
            )
            .unwrap();
        }
        if self.lost > 0 {
            writeln!(
                out,
                "  not counted: what {} test{} left running",
                self.lost,
                plural(self.lost)
            )
            .unwrap();
        }
        out
    }

    /// The `coverage` of `puy.test/1`.
    pub(super) fn write_json(&self, w: &mut JsonWriter) {
        let (lines, run) = self.totals();
        w.field_object("coverage");
        json_totals(w, lines, run);
        w.field_array("generic_not_instantiated");
        for name in &self.generic {
            w.string(name);
        }
        w.end_array().end_field();
        w.field_number("tests_not_counted", self.lost);
        w.field_array("files");
        for f in &self.files {
            w.begin_object();
            w.field_string("file", &f.path);
            json_totals(w, f.lines.len(), f.lines_run());
            w.field_array("line_counts");
            for (line, count) in &f.lines {
                w.begin_object();
                w.field_number("line", line).field_number("count", count);
                w.end_object();
            }
            w.end_array().end_field();
            w.field_array("functions");
            for r in &f.routines {
                w.begin_object();
                w.field_string("name", &r.name);
                w.field_number("line", r.line)
                    .field_number("count", r.calls);
                w.end_object();
            }
            w.end_array().end_field();
            w.end_object();
        }
        w.end_array().end_field();
        w.end_object().end_field();
    }

    /// The LCOV trace file.
    pub(super) fn lcov(&self) -> String {
        let mut out = String::new();
        for f in &self.files {
            writeln!(out, "TN:\nSF:{}", f.path).unwrap();
            for r in &f.routines {
                writeln!(out, "FN:{},{}", r.line, r.name).unwrap();
            }
            for r in &f.routines {
                writeln!(out, "FNDA:{},{}", r.calls, r.name).unwrap();
            }
            let called = f.routines.iter().filter(|r| r.calls > 0).count();
            writeln!(out, "FNF:{}\nFNH:{called}", f.routines.len()).unwrap();
            for (line, count) in &f.lines {
                writeln!(out, "DA:{line},{count}").unwrap();
            }
            writeln!(out, "LF:{}\nLH:{}", f.lines.len(), f.lines_run()).unwrap();
            out.push_str("end_of_record\n");
        }
        out
    }
}

fn json_totals(w: &mut JsonWriter, lines: usize, run: usize) {
    w.field_number("lines", lines)
        .field_number("lines_run", run);
    match percent(run, lines) {
        Some(p) => w.field_number("percent", p),
        None => w.field_null("percent"),
    };
}

/// `run` of `lines` in percent with one digit after the point, rounded down so that only a file
/// whose every line ran has 100.0. `None` without lines.
fn percent(run: usize, lines: usize) -> Option<String> {
    let tenths = (run * 1000).checked_div(lines)?;
    Some(format!("{}.{}", tenths / 10, tenths % 10))
}

#[cfg(test)]
mod tests {
    use super::*;

    // The tests that left something running are told in the text and the JSON.
    #[test]
    fn tests_not_counted_are_told() {
        let report = |lost| Measured::default().report(&ProbeCounts::default(), lost);
        assert_eq!(
            report(1).text(),
            "\ncoverage: no lines to measure\n  \
             not counted: what 1 test left running\n"
        );
        let mut w = JsonWriter::new();
        w.begin_object();
        report(2).write_json(&mut w);
        w.end_object();
        assert_eq!(
            w.finish(),
            "{\"coverage\":{\"lines\":0,\"lines_run\":0,\"percent\":null,\
             \"generic_not_instantiated\":[],\"tests_not_counted\":2,\"files\":[]}}"
        );
    }
}
