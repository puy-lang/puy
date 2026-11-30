//! Deterministic in-memory checks for the HTTP reader's protocol and resource limits.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use puy_core::bytecode::Module;
use puy_core::driver::{CompileOptions, compile};
use puy_core::source::MemorySourceProvider;
use puy_core::vm::{ExitStatus, HashSeed, Isolate, IsolateConfig, RunOutcome};
use puy_host::{Console, HostFuture, HostSet, OutStream, ready};

const DRIVER: &[u8] = include_bytes!("../../../tests/fuzz/http/driver.pas");

macro_rules! seed {
    ($name:literal) => {
        include_bytes!(concat!("../../../tests/fuzz/http/seeds/", $name, ".bin"))
    };
}

const SEEDS: &[&[u8]] = &[
    seed!("request"),
    seed!("request-10"),
    seed!("request-leading-line"),
    seed!("request-pipeline"),
    seed!("request-fixed"),
    seed!("request-chunked"),
    seed!("response-eof"),
    seed!("response-fixed"),
    seed!("response-trailer"),
    seed!("response-interim"),
    seed!("response-head"),
    seed!("response-cached"),
];
const INTERESTING: &[u8] = b"\x00\t\n\r :;09afF\x7f\x80\xff";
const MAX_INPUT: usize = 8192;

#[derive(Default)]
struct Output {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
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

struct Rng(u64);

impl Rng {
    fn index(&mut self, count: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) % count as u64) as usize
    }
}

fn mutate(rng: &mut Rng, input: &mut Vec<u8>) {
    let operation = rng.index(6);
    if input.is_empty() && matches!(operation, 0 | 1 | 3 | 4) {
        input.push(INTERESTING[rng.index(INTERESTING.len())]);
        return;
    }
    match operation {
        0 => {
            let at = rng.index(input.len());
            input[at] ^= 1 << rng.index(8);
        }
        1 => {
            let at = rng.index(input.len());
            input[at] = INTERESTING[rng.index(INTERESTING.len())];
        }
        2 => input.insert(
            rng.index(input.len() + 1),
            INTERESTING[rng.index(INTERESTING.len())],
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
            let seed = SEEDS[rng.index(SEEDS.len())];
            let lines: Vec<_> = seed[1..]
                .split_inclusive(|&b| b == b'\n')
                .filter(|line| line.ends_with(b"\r\n"))
                .collect();
            let line = lines[rng.index(lines.len())];
            let dest = rng.index(input.len() + 1);
            input.splice(dest..dest, line.iter().copied());
        }
    }
    input.truncate(MAX_INPUT);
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

fn run_input(
    module: &Arc<Module>,
    input: &[u8],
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
        .start_main(vec!["http_fuzz.pas".into()])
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

fn check_input(module: &Arc<Module>, input: &[u8], seed: u64, iteration: usize, original: bool) {
    let output = Rc::new(RefCell::new(Output::default()));
    let result = run_input(module, input, output.clone());
    let output = output.borrow();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let valid_rejection = !original
        && ["400", "413", "414", "431", "501", "505"]
            .iter()
            .any(|code| {
                stdout
                    .strip_prefix("rejected ")
                    .and_then(|text| text.strip_suffix('\n'))
                    == Some(*code)
            });
    assert!(
        result.is_ok() && output.stderr.is_empty() && (stdout == "ok\n" || valid_rejection),
        "seed {seed}, iteration {iteration}, original {original}, input {input:02x?}: {result:?}\nstdout: {stdout:?}\nstderr: {:?}",
        String::from_utf8_lossy(&output.stderr),
    );
}

fn setting<T: std::str::FromStr>(name: &str, default: T) -> T {
    match std::env::var(name) {
        Ok(value) => value
            .parse()
            .unwrap_or_else(|_| panic!("{name}: invalid value {value:?}")),
        Err(std::env::VarError::NotPresent) => default,
        Err(error) => panic!("{name}: {error}"),
    }
}

// Every input produces one protocol result and releases all Pascal allocations on exit.
#[test]
fn http_reader_handles_bounded_input() {
    let options = CompileOptions {
        extensions: puy_stdlib_ext::extensions(),
        ..Default::default()
    };
    let compiled = compile(
        "http_fuzz.pas",
        DRIVER.to_vec(),
        &mut MemorySourceProvider::new(),
        &options,
    );
    let module = Arc::new(
        compiled
            .stages
            .module
            .unwrap_or_else(|| panic!("{:?}", compiled.diagnostics)),
    );
    let runs = setting("PUY_HTTP_FUZZ_RUNS", 1_000);
    let seed = setting("PUY_HTTP_FUZZ_SEED", 1);
    let mut rng = Rng(if seed == 0 { u64::MAX } else { seed });
    for (index, input) in SEEDS.iter().enumerate() {
        check_input(&module, input, seed, index, true);
    }
    for iteration in 0..runs {
        let mut input = SEEDS[rng.index(SEEDS.len())].to_vec();
        for _ in 0..=rng.index(8) {
            mutate(&mut rng, &mut input);
        }
        check_input(&module, &input, seed, iteration, false);
    }
}
