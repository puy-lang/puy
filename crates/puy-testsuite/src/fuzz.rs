//! Deterministic fuzzing of a parser written in Pascal: a driver program reads one input from
//! its console, and each run must end in a result the driver prints, with no failure and no
//! leak (`tests/fuzz/`; `crates/puy-testsuite/tests/*_fuzz.rs`).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use puy_core::bytecode::Module;
use puy_core::driver::{CompileOptions, compile};
use puy_core::source::MemorySourceProvider;
use puy_core::vm::{ExitStatus, HashSeed, Isolate, IsolateConfig, RunOutcome};
use puy_host::{Console, HostFuture, HostSet, OutStream, ready};

use crate::FixedRandom;

/// What a run of the driver wrote.
#[derive(Default)]
pub struct Output {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

struct MemoryConsole {
    input: Vec<u8>,
    position: usize,
    output: Rc<RefCell<Output>>,
}

impl Console for MemoryConsole {
    fn read(&mut self, max: usize) -> HostFuture<Vec<u8>> {
        let count = max.min(self.input.len() - self.position);
        let end = self.position + count;
        let bytes = self.input[self.position..end].to_vec();
        self.position = end;
        ready(Ok(bytes))
    }

    fn write(&mut self, stream: OutStream, bytes: &[u8]) -> HostFuture<()> {
        let mut output = self.output.borrow_mut();
        match stream {
            OutStream::Stdout => output.stdout.extend_from_slice(bytes),
            OutStream::Stderr => output.stderr.extend_from_slice(bytes),
        }
        ready(Ok(()))
    }
}

/// A xorshift generator: the same seed gives the same inputs on every machine.
pub struct Rng(u64);

impl Rng {
    /// The generator for `seed` (0 is replaced, as xorshift never leaves it).
    pub fn new(seed: u64) -> Self {
        Rng(if seed == 0 { u64::MAX } else { seed })
    }

    /// A number in `0..count`.
    pub fn index(&mut self, count: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) % count as u64) as usize
    }
}

/// Changes `input` once: flips a bit, puts in or inserts one of `interesting`, deletes or
/// duplicates a run of bytes, or inserts the bytes `splice` picks (a piece of a seed). The input
/// is cut to `max_input` bytes.
pub fn mutate(
    rng: &mut Rng,
    input: &mut Vec<u8>,
    interesting: &[u8],
    max_input: usize,
    splice: impl FnOnce(&mut Rng) -> Vec<u8>,
) {
    let operation = rng.index(6);
    if input.is_empty() && matches!(operation, 0 | 1 | 3 | 4) {
        input.push(interesting[rng.index(interesting.len())]);
        return;
    }
    match operation {
        0 => {
            let at = rng.index(input.len());
            input[at] ^= 1 << rng.index(8);
        }
        1 => {
            let at = rng.index(input.len());
            input[at] = interesting[rng.index(interesting.len())];
        }
        2 => input.insert(
            rng.index(input.len() + 1),
            interesting[rng.index(interesting.len())],
        ),
        3 => {
            let at = rng.index(input.len());
            let count = 1 + rng.index(16.min(input.len() - at));
            input.drain(at..at + count);
        }
        4 => {
            let at = rng.index(input.len());
            let count = 1 + rng.index(16.min(input.len() - at));
            let part = input[at..at + count].to_vec();
            let dest = rng.index(input.len() + 1);
            input.splice(dest..dest, part);
        }
        _ => {
            let part = splice(rng);
            let dest = rng.index(input.len() + 1);
            input.splice(dest..dest, part);
        }
    }
    input.truncate(max_input);
}

/// Compiles the driver `source` (named `name`) with the standard library's extensions.
pub fn compile_driver(name: &str, source: &[u8]) -> Arc<Module> {
    let options = CompileOptions {
        extensions: puy_stdlib_ext::extensions(),
        ..Default::default()
    };
    let compiled = compile(
        name,
        source.to_vec(),
        &mut MemorySourceProvider::new(),
        &options,
    );
    Arc::new(
        compiled
            .stages
            .module
            .unwrap_or_else(|| panic!("{:?}", compiled.diagnostics)),
    )
}

fn run(isolate: &mut Isolate) -> Result<ExitStatus, String> {
    for _ in 0..2_000 {
        match isolate.run(10_000) {
            RunOutcome::Finished(status) => return Ok(status),
            RunOutcome::BudgetExhausted => {}
            RunOutcome::Waiting => return Err("the in-memory driver unexpectedly waited".into()),
            RunOutcome::Fatal(error) => return Err(error.message),
        }
    }
    Err("driver did not finish within its instruction budget".into())
}

fn run_isolate(
    module: &Arc<Module>,
    input: &[u8],
    random: Option<i64>,
    output: Rc<RefCell<Output>>,
) -> Result<(), String> {
    let mut isolate = Isolate::new(
        Arc::clone(module),
        HostSet {
            console: Some(Box::new(MemoryConsole {
                input: input.to_vec(),
                position: 0,
                output,
            })),
            random: random.map(|value| Box::new(FixedRandom(value)) as Box<dyn puy_host::Random>),
            ..HostSet::empty()
        },
        IsolateConfig {
            memory_limit: Some(16 * 1024 * 1024),
            leak_check: true,
            hash_seed: HashSeed::Fixed(0),
            extensions: puy_stdlib_ext::extensions(),
            ..Default::default()
        },
    )
    .map_err(|error| format!("isolate: {error}"))?;
    isolate
        .start_main(vec!["fuzz.pas".into()])
        .map_err(|error| format!("start: {error}"))?;
    let status = run(&mut isolate)?;
    isolate.finish();
    let last = run(&mut isolate)?;
    for status in [status, last] {
        if status.failed()
            || status.code != 0
            || status.halted
            || !status.halt_exceptions.is_empty()
            || !status.leaks.is_empty()
        {
            return Err(format!("{status:?}"));
        }
    }
    Ok(())
}

/// Runs the driver on `input` (with the source of random numbers `random`, if any): `Err` if
/// the run failed, halted, raised, or leaked.
pub fn run_driver(
    module: &Arc<Module>,
    input: &[u8],
    random: Option<i64>,
) -> (Result<(), String>, Output) {
    let output = Rc::new(RefCell::new(Output::default()));
    let result = run_isolate(module, input, random, output.clone());
    let output = output.take();
    (result, output)
}

/// The value of the environment variable `name`, or `default` when it is not set.
pub fn setting<T: std::str::FromStr>(name: &str, default: T) -> T {
    match std::env::var(name) {
        Ok(value) => value
            .parse()
            .unwrap_or_else(|_| panic!("{name}: invalid value {value:?}")),
        Err(std::env::VarError::NotPresent) => default,
        Err(error) => panic!("{name}: {error}"),
    }
}
