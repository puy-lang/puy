//! Deterministic in-memory checks for the WebSocket frame reader's protocol checks and limits.

use std::sync::Arc;

use puy_core::bytecode::Module;
use puy_testsuite::fuzz::{Rng, compile_driver, mutate, run_driver, setting};

const DRIVER: &[u8] = include_bytes!("../../../tests/fuzz/websocket/driver.pas");

macro_rules! seed {
    ($name:literal) => {
        include_bytes!(concat!(
            "../../../tests/fuzz/websocket/seeds/",
            $name,
            ".bin"
        ))
    };
}

const SEEDS: &[&[u8]] = &[
    seed!("server-text"),
    seed!("server-fragments"),
    seed!("server-length-64"),
    seed!("client-frames"),
    seed!("client-utf8"),
];
// Opcodes with and without FIN and RSV, the length forms, a close code, and bytes that break
// UTF-8.
const INTERESTING: &[u8] =
    b"\x00\x01\x02\x03\x08\x09\x0a\x7d\x7e\x7f\x80\x81\x82\x88\x89\xc0\xe8\xed\xff";
const MAX_INPUT: usize = 4096;
// The source of random numbers for a client's masking keys.
const RANDOM: i64 = 12345;

// A run of up to 32 bytes of a seed, past its mode byte.
fn seed_piece(rng: &mut Rng) -> Vec<u8> {
    let seed = &SEEDS[rng.index(SEEDS.len())][1..];
    let at = rng.index(seed.len());
    let count = 1 + rng.index(32.min(seed.len() - at));
    seed[at..at + count].to_vec()
}

fn check_input(module: &Arc<Module>, input: &[u8], seed: u64, iteration: usize, original: bool) {
    let (result, output) = run_driver(module, input, Some(RANDOM));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let valid_rejection = !original
        && ["1002", "1006", "1007", "1009"].iter().any(|code| {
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

// Every input ends in the peer's closing handshake or one rejection with a close code, and
// releases all Pascal allocations on exit.
#[test]
fn websocket_reader_handles_bounded_input() {
    let module = compile_driver("websocket_fuzz.pas", DRIVER);
    let runs = setting("PUY_WEBSOCKET_FUZZ_RUNS", 1_000);
    let seed = setting("PUY_WEBSOCKET_FUZZ_SEED", 1);
    let mut rng = Rng::new(seed);
    for (index, input) in SEEDS.iter().enumerate() {
        check_input(&module, input, seed, index, true);
    }
    for iteration in 0..runs {
        let mut input = SEEDS[rng.index(SEEDS.len())].to_vec();
        for _ in 0..=rng.index(8) {
            mutate(&mut rng, &mut input, INTERESTING, MAX_INPUT, seed_piece);
        }
        check_input(&module, &input, seed, iteration, false);
    }
}
