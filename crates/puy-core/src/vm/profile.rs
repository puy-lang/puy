//! The profile of a program (`docs/spec/profile.md`): the times the probes added up by call path
//! ([`CallTree`]) and by where the tasks waited ([`Waits`]), and what is written of them and of the
//! calls ([`Profile`]).

use std::collections::HashMap;
use std::time::Duration;

use crate::bytecode::Module;
use crate::diagnostics::json::JsonWriter;

/// The path of no call in a [`CallTree`]: the times when no function runs are added to it.
pub(super) const ROOT: u32 = 0;

/// `Node::func` of [`ROOT`].
const NO_FUNC: u32 = u32::MAX;

/// How many calls deep the paths are kept as they are. Deeper, a function that the path has
/// already past this depth is not added again: a recursion a million calls deep would make as
/// many paths, each of them as long. Which functions are in a path stays right, and so do the
/// times of the functions.
const WHOLE_DEPTH: u32 = 128;

/// The name of [`ROOT`] in the report: no function has it.
const RUNTIME: &str = "<runtime>";

/// The rows of the text report.
const ROWS: usize = 30;

#[derive(Debug, Clone, Copy)]
struct Node {
    func: u32,
    parent: u32,
    depth: u32,
    /// The time the function of the node itself ran, in milliseconds.
    time: u64,
    /// The time the tasks waited in the function of the node itself.
    wait: u64,
}

/// The times of the call paths, as a tree of the functions called. A node comes after its parent.
#[derive(Debug)]
pub(super) struct CallTree {
    nodes: Vec<Node>,
    /// The node of a function called from a node.
    children: HashMap<(u32, u32), u32>,
}

impl Default for CallTree {
    fn default() -> Self {
        CallTree {
            nodes: vec![Node {
                func: NO_FUNC,
                parent: ROOT,
                depth: 0,
                time: 0,
                wait: 0,
            }],
            children: HashMap::new(),
        }
    }
}

impl CallTree {
    fn child(&mut self, parent: u32, func: u32) -> u32 {
        *self.children.entry((parent, func)).or_insert_with(|| {
            self.nodes.push(Node {
                func,
                parent,
                depth: self.nodes[parent as usize].depth + 1,
                time: 0,
                wait: 0,
            });
            (self.nodes.len() - 1) as u32
        })
    }

    /// The path `path` with a call of `func` after it (`path` itself for a function it has past
    /// [`WHOLE_DEPTH`]).
    pub(super) fn called(&mut self, path: u32, func: u32) -> u32 {
        let mut n = self.nodes[path as usize];
        while n.depth > WHOLE_DEPTH {
            if n.func == func {
                return path;
            }
            n = self.nodes[n.parent as usize];
        }
        self.child(path, func)
    }

    /// The node of the function `running` (`None`: the runtime itself, outside every function),
    /// the last one called in `path`.
    pub(super) fn running(&mut self, path: u32, running: Option<u32>) -> u32 {
        match running {
            // `called` left it out of the end of the path
            Some(func) if self.nodes[path as usize].func != func => self.child(path, func),
            _ => path,
        }
    }

    /// Adds `time` to the time the function of `node` ran.
    pub(super) fn add(&mut self, node: u32, time: u64) {
        self.nodes[node as usize].time += time;
    }

    /// Adds `time` to the time waited in the function of `node`.
    pub(super) fn add_wait(&mut self, node: u32, time: u64) {
        self.nodes[node as usize].wait += time;
    }

    /// Adds the times of `other`.
    pub(super) fn merge(&mut self, other: &CallTree) {
        let mut here = vec![ROOT; other.nodes.len()];
        for (i, n) in other.nodes.iter().enumerate() {
            if i != ROOT as usize {
                here[i] = self.child(here[n.parent as usize], n.func);
            }
            let node = &mut self.nodes[here[i] as usize];
            node.time += n.time;
            node.wait += n.wait;
        }
    }

    /// The functions of the path of `node`, innermost first.
    fn functions(&self, node: u32) -> impl Iterator<Item = u32> + '_ {
        std::iter::successors(Some(node), |&n| Some(self.nodes[n as usize].parent))
            .take_while(|&n| n != ROOT)
            .map(|n| self.nodes[n as usize].func)
    }

    /// The path of `node` as the folded form writes it.
    fn folded_path(&self, module: &Module, node: u32) -> String {
        let mut names: Vec<String> = self
            .functions(node)
            .map(|f| module.funcs[f as usize].name.replace(';', ":"))
            .collect();
        if names.is_empty() {
            return RUNTIME.to_string();
        }
        names.reverse();
        names.join(";")
    }

    /// The paths of the nodes with a time by `time`, in the order of the paths, those of the same
    /// names added together.
    fn stacks(&self, module: &Module, time: impl Fn(&Node) -> u64) -> Vec<(String, u64)> {
        let mut stacks: HashMap<String, u64> = HashMap::new();
        for (i, node) in self.nodes.iter().enumerate() {
            let ms = time(node);
            if ms > 0 {
                *stacks
                    .entry(self.folded_path(module, i as u32))
                    .or_default() += ms;
            }
        }
        let mut stacks: Vec<_> = stacks.into_iter().collect();
        stacks.sort();
        stacks
    }
}

/// The waits of the tasks by where they waited: a function and a line.
#[derive(Debug, Default)]
pub(super) struct Waits(HashMap<(u32, u32), Waited>);

#[derive(Debug, Default, Clone, Copy)]
struct Waited {
    ms: u64,
    count: u64,
}

impl Waits {
    /// Adds `count` waits at `place` that took `ms` milliseconds together.
    pub(super) fn add(&mut self, place: (u32, u32), ms: u64, count: u64) {
        let waited = self.0.entry(place).or_default();
        waited.ms += ms;
        waited.count += count;
    }

    /// Adds the waits of `other`.
    pub(super) fn merge(&mut self, other: &Waits) {
        for (&place, w) in &other.0 {
            self.add(place, w.ms, w.count);
        }
    }

    /// The places as the report shows them, those waited at longest first.
    fn places(&self, module: &Module) -> Vec<WaitedPlace> {
        let mut rows: HashMap<(&str, u32, u32), Waited> = HashMap::new();
        for (&(func, line), w) in &self.0 {
            let f = &module.funcs[func as usize];
            // The instances of a generic function are of one name
            let row = rows.entry((&f.name, f.file, line)).or_default();
            row.ms += w.ms;
            row.count += w.count;
        }
        let mut places: Vec<WaitedPlace> = rows
            .into_iter()
            .map(|((function, file, line), w)| WaitedPlace {
                function: function.to_string(),
                file: module.file_path(file).unwrap_or_default().to_string(),
                line,
                ms: w.ms,
                count: w.count,
            })
            .collect();
        places.sort_by(|a, b| {
            (b.ms, b.count)
                .cmp(&(a.ms, a.count))
                .then_with(|| (&a.function, &a.file, a.line).cmp(&(&b.function, &b.file, b.line)))
        });
        places
    }
}

/// What the program spent in a function, or in the functions of one name (overloads).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfiledFunction {
    pub name: String,
    /// Milliseconds in the function itself.
    pub self_ms: u64,
    /// Milliseconds in the function and what it called, once for a recursive one.
    pub total_ms: u64,
    /// `None` for `<runtime>`, which is no function.
    pub calls: Option<u64>,
}

/// A line where tasks waited.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitedPlace {
    pub function: String,
    pub file: String,
    pub line: u32,
    /// Milliseconds from when a task started to wait to when it went on, of all the waits
    /// together.
    pub ms: u64,
    pub count: u64,
}

/// The profile of a run (`docs/spec/profile.md`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    /// The functions called or measured, those with the most time of their own first.
    pub functions: Vec<ProfiledFunction>,
    /// The milliseconds of each call path, its functions joined by `;`, in the order of the
    /// paths.
    pub stacks: Vec<(String, u64)>,
    /// The milliseconds the isolates ran, all of them together.
    pub running_ms: u64,
    /// Where the tasks waited, the longest first.
    pub waits: Vec<WaitedPlace>,
    /// The milliseconds waited in each call path, as `stacks`.
    pub wait_stacks: Vec<(String, u64)>,
}

impl Profile {
    pub(super) fn new(module: &Module, calls: &[u64], times: &CallTree, waits: &Waits) -> Profile {
        let mut functions: Vec<ProfiledFunction> = Vec::new();
        let mut rows: HashMap<&str, usize> = HashMap::new();
        let mut row_of = |functions: &mut Vec<ProfiledFunction>, func: u32| {
            let name = match module.funcs.get(func as usize) {
                Some(f) => f.name.as_str(),
                None => RUNTIME,
            };
            *rows.entry(name).or_insert_with(|| {
                functions.push(ProfiledFunction {
                    name: name.to_string(),
                    self_ms: 0,
                    total_ms: 0,
                    calls: (func != NO_FUNC).then_some(0),
                });
                functions.len() - 1
            })
        };
        for (func, &n) in calls.iter().enumerate().filter(|&(_, &n)| n > 0) {
            let row = row_of(&mut functions, func as u32);
            *functions[row].calls.get_or_insert(0) += n;
        }
        let mut running_ms = 0;
        for (i, node) in times.nodes.iter().enumerate().filter(|(_, n)| n.time > 0) {
            running_ms += node.time;
            let mut path: Vec<usize> = times
                .functions(i as u32)
                .map(|f| row_of(&mut functions, f))
                .collect();
            if path.is_empty() {
                path.push(row_of(&mut functions, NO_FUNC));
            }
            functions[path[0]].self_ms += node.time;
            path.sort_unstable();
            path.dedup();
            for row in path {
                functions[row].total_ms += node.time;
            }
        }
        functions.sort_by(|a, b| {
            (b.self_ms, b.total_ms, b.calls)
                .cmp(&(a.self_ms, a.total_ms, a.calls))
                .then_with(|| a.name.cmp(&b.name))
        });
        Profile {
            functions,
            stacks: times.stacks(module, |n| n.time),
            running_ms,
            waits: waits.places(module),
            wait_stacks: times.stacks(module, |n| n.wait),
        }
    }

    /// The text report: the functions with the most time of their own, then where the tasks waited
    /// the longest, if any did, each line ended. `elapsed` is how long the run took.
    pub fn render(&self, elapsed: Duration) -> String {
        let mut out = self.render_functions(elapsed);
        if !self.waits.is_empty() {
            out.push_str(&self.render_waits());
        }
        out
    }

    fn render_functions(&self, elapsed: Duration) -> String {
        let share = |ms: u64| {
            let of = self.running_ms.max(1) as f64;
            format!("{:.1}%", ms as f64 * 100.0 / of)
        };
        let rows: Vec<[String; 6]> = self
            .functions
            .iter()
            .take(ROWS)
            .map(|f| {
                [
                    format!("{} ms", f.self_ms),
                    share(f.self_ms),
                    format!("{} ms", f.total_ms),
                    share(f.total_ms),
                    f.calls.map_or("-".to_string(), |n| n.to_string()),
                    f.name.clone(),
                ]
            })
            .collect();
        let width = |column: usize, least: usize| {
            rows.iter().map(|r| r[column].len()).fold(least, usize::max)
        };
        // The heads of the times stand over the milliseconds and the share
        let (self_w, total_w, calls_w) = (width(0, 4), width(2, 4), width(4, 5));
        let mut out = format!(
            "profile: {} ms running, {} ms elapsed (1 ms samples)\n",
            self.running_ms,
            elapsed.as_millis()
        );
        if rows.is_empty() {
            return out;
        }
        out.push_str(&format!(
            "  {:>sw$}  {:>tw$}  {:>calls_w$}  function\n",
            "self",
            "total",
            "calls",
            sw = self_w + 8,
            tw = total_w + 8,
        ));
        for [self_ms, self_share, total_ms, total_share, calls, name] in &rows {
            out.push_str(&format!(
                "  {self_ms:>self_w$}  {self_share:>6}  {total_ms:>total_w$}  {total_share:>6}  \
                 {calls:>calls_w$}  {name}\n"
            ));
        }
        out.push_str(&more(self.functions.len() - rows.len(), "function"));
        out
    }

    fn render_waits(&self) -> String {
        let rows: Vec<[String; 3]> = self
            .waits
            .iter()
            .take(ROWS)
            .map(|w| {
                [
                    format!("{} ms", w.ms),
                    w.count.to_string(),
                    format!("{} ({}:{})", w.function, w.file, w.line),
                ]
            })
            .collect();
        let width = |column: usize, head: &str| {
            let widths = rows.iter().map(|r| r[column].len());
            widths.fold(head.len(), usize::max)
        };
        let (time_w, count_w) = (width(0, "time"), width(1, "count"));
        let mut out = format!(
            "waits: {} ms (waits at the same time are added up)\n  {:>time_w$}  {:>count_w$}  place\n",
            self.waiting_ms(),
            "time",
            "count",
        );
        for [time, count, place] in &rows {
            out.push_str(&format!("  {time:>time_w$}  {count:>count_w$}  {place}\n"));
        }
        out.push_str(&more(self.waits.len() - rows.len(), "place"));
        out
    }

    fn waiting_ms(&self) -> u64 {
        self.waits.iter().map(|w| w.ms).sum()
    }

    /// The report as one line of JSON (`puy.profile/1`), with every function and every place of a
    /// wait.
    pub fn to_json(&self, elapsed: Duration) -> String {
        let mut w = JsonWriter::new();
        w.begin_object();
        w.field_string("schema", "puy.profile/1");
        w.field_number("running_ms", self.running_ms);
        w.field_number("elapsed_ms", elapsed.as_millis());
        w.field_number("waiting_ms", self.waiting_ms());
        w.field_array("functions");
        for f in &self.functions {
            w.begin_object();
            w.field_string("function", &f.name);
            w.field_number("self_ms", f.self_ms);
            w.field_number("total_ms", f.total_ms);
            match f.calls {
                Some(n) => w.field_number("calls", n),
                None => w.field_null("calls"),
            };
            w.end_object();
        }
        w.end_array().end_field();
        w.field_array("waits");
        for p in &self.waits {
            w.begin_object();
            w.field_string("function", &p.function);
            w.field_string("file", &p.file);
            w.field_number("line", p.line);
            w.field_number("waiting_ms", p.ms);
            w.field_number("count", p.count);
            w.end_object();
        }
        w.end_array().end_field();
        w.end_object();
        w.finish()
    }

    /// The call paths in the folded form that the tools for flame graphs read: a line each, the
    /// functions from the outermost joined by `;`, a space and the milliseconds.
    pub fn folded(&self) -> String {
        folded(&self.stacks)
    }

    /// The call paths the tasks waited in, with the milliseconds waited, as [`Profile::folded`].
    pub fn folded_waits(&self) -> String {
        folded(&self.wait_stacks)
    }
}

fn folded(stacks: &[(String, u64)]) -> String {
    stacks
        .iter()
        .map(|(path, ms)| format!("{path} {ms}\n"))
        .collect()
}

/// The line that counts the `n` rows of a table left out, each a `what` (none: no line).
fn more(n: usize, what: &str) -> String {
    match n {
        0 => String::new(),
        1 => format!("  ... and 1 more {what}\n"),
        _ => format!("  ... and {n} more {what}s\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn function(name: &str, self_ms: u64, total_ms: u64, calls: Option<u64>) -> ProfiledFunction {
        ProfiledFunction {
            name: name.to_string(),
            self_ms,
            total_ms,
            calls,
        }
    }

    fn profile(functions: Vec<ProfiledFunction>) -> Profile {
        Profile {
            running_ms: functions.iter().map(|f| f.self_ms).sum(),
            functions,
            stacks: Vec::new(),
            waits: Vec::new(),
            wait_stacks: Vec::new(),
        }
    }

    // The columns are as wide as their widest cell, and the shares are of the time running.
    #[test]
    fn text_report() {
        let p = profile(vec![
            function("T.Small", 202, 202, Some(4_000_000)),
            function("T.Spin", 190, 392, Some(2)),
            function("<runtime>", 20, 20, None),
        ]);
        assert_eq!(
            p.render(Duration::from_micros(1_203_900)),
            "\
profile: 412 ms running, 1203 ms elapsed (1 ms samples)
            self           total    calls  function
  202 ms   49.0%  202 ms   49.0%  4000000  T.Small
  190 ms   46.1%  392 ms   95.1%        2  T.Spin
   20 ms    4.9%   20 ms    4.9%        -  <runtime>
"
        );
    }

    // A run too short for a sample still shows the calls; one without calls is the first line.
    #[test]
    fn text_report_without_time() {
        let p = profile(vec![function("T.<main>", 0, 0, Some(1))]);
        assert_eq!(
            p.render(Duration::ZERO),
            "\
profile: 0 ms running, 0 ms elapsed (1 ms samples)
          self         total  calls  function
  0 ms    0.0%  0 ms    0.0%      1  T.<main>
"
        );
        assert_eq!(
            profile(Vec::new()).render(Duration::ZERO),
            "profile: 0 ms running, 0 ms elapsed (1 ms samples)\n"
        );
    }

    // The text stops after 30 functions and counts the rest; the JSON has them all.
    #[test]
    fn long_reports_are_cut_in_the_text_only() {
        for (count, last) in [
            (30, "  1 ms    3.3%  1 ms    3.3%      1  T.F29"),
            (31, "  ... and 1 more function"),
            (33, "  ... and 3 more functions"),
        ] {
            let functions = (0..count).map(|i| function(&format!("T.F{i}"), 1, 1, Some(1)));
            let p = profile(functions.collect());
            let text = p.render(Duration::ZERO);
            assert_eq!(text.lines().last(), Some(last), "{count}");
            let json = p.to_json(Duration::ZERO);
            assert_eq!(json.matches("\"function\"").count(), count, "{count}");
        }
    }

    #[test]
    fn json_report() {
        let p = profile(vec![
            function("T.Work", 5, 7, Some(3)),
            function("<runtime>", 2, 2, None),
        ]);
        assert_eq!(
            p.to_json(Duration::from_millis(9)),
            "{\"schema\":\"puy.profile/1\",\"running_ms\":7,\"elapsed_ms\":9,\"waiting_ms\":0,\"functions\":[\
             {\"function\":\"T.Work\",\"self_ms\":5,\"total_ms\":7,\"calls\":3},\
             {\"function\":\"<runtime>\",\"self_ms\":2,\"total_ms\":2,\"calls\":null}],\"waits\":[]}"
        );
    }

    fn place(line: u32, ms: u64, count: u64) -> WaitedPlace {
        WaitedPlace {
            function: "T.Work".to_string(),
            file: "t.pas".to_string(),
            line,
            ms,
            count,
        }
    }

    // The table of the waits follows that of the functions, and is cut as it is; without a wait
    // there is none (`text_report`). The JSON has them all.
    #[test]
    fn report_of_waits() {
        let mut p = profile(vec![function("T.Work", 1, 1, Some(1))]);
        p.waits = vec![place(12, 5000, 1), place(30, 7, 12_345)];
        assert_eq!(
            p.render(Duration::from_millis(9)),
            "\
profile: 1 ms running, 9 ms elapsed (1 ms samples)
          self         total  calls  function
  1 ms  100.0%  1 ms  100.0%      1  T.Work
waits: 5007 ms (waits at the same time are added up)
     time  count  place
  5000 ms      1  T.Work (t.pas:12)
     7 ms  12345  T.Work (t.pas:30)
"
        );
        let json = p.to_json(Duration::from_millis(9));
        assert!(
            json.starts_with(
                "{\"schema\":\"puy.profile/1\",\"running_ms\":1,\"elapsed_ms\":9,\
                 \"waiting_ms\":5007,\"functions\":["
            ),
            "{json}"
        );
        assert!(
            json.ends_with(
                "\"waits\":[{\"function\":\"T.Work\",\"file\":\"t.pas\",\"line\":12,\
                 \"waiting_ms\":5000,\"count\":1},{\"function\":\"T.Work\",\"file\":\"t.pas\",\
                 \"line\":30,\"waiting_ms\":7,\"count\":12345}]}"
            ),
            "{json}"
        );
        p.waits = (0..32).map(|i| place(i, 1, 1)).collect();
        let text = p.render(Duration::ZERO);
        assert_eq!(text.lines().last(), Some("  ... and 2 more places"));
        let json = p.to_json(Duration::ZERO);
        assert_eq!(json.matches("\"line\"").count(), 32);
    }
}
