//! Deterministic mutations of CBOR input, fed through the Pascal reader in a bounded isolate.

use std::fmt::Write;
use std::sync::Arc;

use puy_core::bytecode::Module;
use puy_core::driver::{CompileOptions, compile};
use puy_core::source::MemorySourceProvider;
use puy_core::vm::{ExitStatus, HashSeed, Isolate, IsolateConfig, RunOutcome};
use puy_host::HostSet;

const DRIVER: &[u8] = include_bytes!("../../../tests/fuzz/cbor/driver.pas");
const SEEDS: &[&[u8]] = &[
    b"\x18\xff",
    b"\x43abc",
    b"\x5f\x41a\x40\xff",
    b"\x7f\x62\xc2\xa2\x61z\xff",
    b"\x83\x20\xf9\xc0\x00\xf6",
    b"\xbf\x61a\x9f\x01\x02\xff\xff",
    b"\xa1\x61x\xa1\x61y\xf5",
    b"\xc4\x82\x20\x0f",
];
const INVALID: &[&[u8]] = &[
    b"",
    b"\x9a\xff\xff\xff\xff",
    b"\x7f\x61\xc2\x61\xa2\xff",
    b"\xa2\x61x\x00\x61x\x01",
    b"\xbf\x61a\xff",
    b"\xc2\x40",
    b"\xc4\x82\x20",
    b"\xf8\x20",
    b"\x9e",
    b"\xdf\x00",
];

const CURRENCY_SEEDS: &[&[u8]] = &[
    b"\x22",
    b"\xf9\x3e\x00",
    b"\xc4\x82\x23\x3b\x7f\xff\xff\xff\xff\xff\xff\xff",
    b"\xc4\x82\x23\x19\x3a\x98",
    b"\xc4\x82\x02\x03",
];
const INVALID_CURRENCY: &[&[u8]] = &[
    b"\x60",
    b"\xc4\x82\x24\x19\x30\x39",
    b"\xc4\x82\x1b\xff\xff\xff\xff\xff\xff\xff\xff\x01",
    b"\xc4\x82\x20\xc2\x41\x0f",
];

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
    if input.is_empty() || rng.index(3) == 0 {
        input.insert(rng.index(input.len() + 1), rng.index(256) as u8);
    } else {
        let i = rng.index(input.len());
        if rng.index(2) == 0 {
            input.remove(i);
        } else {
            input[i] ^= 1 << rng.index(8);
        }
    }
}

fn run(isolate: &mut Isolate) -> Result<ExitStatus, String> {
    for _ in 0..100 {
        match isolate.run(10_000) {
            RunOutcome::Finished(status) => return Ok(status),
            RunOutcome::BudgetExhausted => {}
            RunOutcome::Waiting => return Err("the in-memory driver unexpectedly waited".into()),
            RunOutcome::Fatal(error) => return Err(error.message),
        }
    }
    Err("driver did not finish within its instruction budget".into())
}

fn run_input(module: &Arc<Module>, input: &[u8], expected: &str, key: &str) -> Result<(), String> {
    let mut hex = String::with_capacity(input.len() * 2);
    for byte in input {
        write!(&mut hex, "{byte:02x}").expect("formatting into a String cannot fail");
    }
    let mut isolate = Isolate::new(
        Arc::clone(module),
        HostSet::empty(),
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
        .start_main(vec![
            "cbor_fuzz.pas".into(),
            expected.into(),
            hex,
            key.into(),
        ])
        .map_err(|error| format!("start: {error}"))?;
    let status = run(&mut isolate)?;
    isolate.finish();
    for status in [status, run(&mut isolate)?] {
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

fn setting(name: &str, default: u64) -> u64 {
    match std::env::var(name) {
        Ok(value) => value
            .parse()
            .unwrap_or_else(|_| panic!("{name}: invalid value {value:?}")),
        Err(std::env::VarError::NotPresent) => default,
        Err(error) => panic!("{name}: {error}"),
    }
}

// Every input terminates and either succeeds or raises only ESerializationError.
#[test]
fn cbor_reader_handles_bounded_input() {
    let compiled = compile(
        "cbor_fuzz.pas",
        DRIVER.to_vec(),
        &mut MemorySourceProvider::new(),
        &CompileOptions {
            extensions: puy_stdlib_ext::extensions(),
            ..Default::default()
        },
    );
    let module = Arc::new(
        compiled
            .stages
            .module
            .unwrap_or_else(|| panic!("{:?}", compiled.diagnostics)),
    );
    let variants = [
        ("x", SEEDS, INVALID),
        ("c", CURRENCY_SEEDS, INVALID_CURRENCY),
    ];
    for (key, valid, invalid) in variants {
        for (cases, expected) in [(valid, "valid"), (invalid, "invalid")] {
            for input in cases {
                run_input(&module, input, expected, key)
                    .unwrap_or_else(|reason| panic!("{key}: {expected} {input:02x?}: {reason}"));
            }
        }
    }
    let runs = setting("PUY_CBOR_FUZZ_RUNS", 1_000);
    let seed = setting("PUY_CBOR_FUZZ_SEED", 1);
    let mut rng = Rng(seed.max(1));
    for iteration in 0..runs {
        let (key, seeds, _) = variants[(iteration % variants.len() as u64) as usize];
        let mut input = seeds[rng.index(seeds.len())].to_vec();
        for _ in 0..=rng.index(8) {
            mutate(&mut rng, &mut input);
        }
        run_input(&module, &input, "", key).unwrap_or_else(|reason| {
            panic!("seed {seed}, case {iteration}, key {key}, {input:02x?}: {reason}")
        });
    }
}
