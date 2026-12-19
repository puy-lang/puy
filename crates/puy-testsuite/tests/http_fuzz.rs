//! Deterministic in-memory checks for the HTTP reader's protocol and resource limits.

use puy_testsuite::fuzz::{Rng, compile_driver, mutate, run_driver, setting};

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

// A whole line (CRLF included) of a seed, past its mode byte.
fn seed_line(rng: &mut Rng) -> Vec<u8> {
    let seed = SEEDS[rng.index(SEEDS.len())];
    let lines: Vec<_> = seed[1..]
        .split_inclusive(|&b| b == b'\n')
        .filter(|line| line.ends_with(b"\r\n"))
        .collect();
    lines[rng.index(lines.len())].to_vec()
}

fn check_input(
    module: &std::sync::Arc<puy_core::bytecode::Module>,
    input: &[u8],
    seed: u64,
    iteration: usize,
    original: bool,
) {
    let (result, output) = run_driver(module, input, None);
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

// Every input produces one protocol result and releases all Pascal allocations on exit.
#[test]
fn http_reader_handles_bounded_input() {
    let module = compile_driver("http_fuzz.pas", DRIVER);
    let runs = setting("PUY_HTTP_FUZZ_RUNS", 1_000);
    let seed = setting("PUY_HTTP_FUZZ_SEED", 1);
    let mut rng = Rng::new(seed);
    for (index, input) in SEEDS.iter().enumerate() {
        check_input(&module, input, seed, index, true);
    }
    for iteration in 0..runs {
        let mut input = SEEDS[rng.index(SEEDS.len())].to_vec();
        for _ in 0..=rng.index(8) {
            mutate(&mut rng, &mut input, INTERESTING, MAX_INPUT, seed_line);
        }
        check_input(&module, &input, seed, iteration, false);
    }
}
