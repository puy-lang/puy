//! `Random`, `Randomize` and `RandSeed` of `System` (requirements §8.9): the state of the
//! isolate's sequence and the intrinsic `RandomOp` (`I108`; `docs/spec/bytecode.md` 2.29).
//!
//! The algorithm is the one of `TRandom` (`docs/spec/stdlib/Puy.Random/README.md` chapter 3):
//! xoshiro256** with its state made by SplitMix64 from a 64-bit seed. `TRandom` writes it in
//! Pascal; this is the same steps in Rust, and neither shares its state with the other.

use super::host::host_rt_error;
use super::{Isolate, RtError, Step, exc, f64_slot, rt};
use crate::bytecode::random_op as op;

/// What the source of random numbers is asked for (`docs/spec/stdlib/Puy.Random/README.md` 2).
const SOURCE: &str = "the source of random numbers";

/// The xoshiro256** generator (`docs/spec/stdlib/Puy.Random/README.md` 3.1, 3.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Xoshiro([u64; 4]);

impl Xoshiro {
    /// The state SplitMix64 makes from `seed` (3.1).
    pub(super) fn new(seed: u64) -> Xoshiro {
        let mut x = seed;
        let mut s = [0; 4];
        for w in &mut s {
            x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
            *w = super::hash::mix64(x);
        }
        Xoshiro(s)
    }

    /// The next value of the sequence (3.2).
    pub(super) fn next_u64(&mut self) -> u64 {
        let s = &mut self.0;
        let result = s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = s[1] << 17;
        s[2] ^= s[0];
        s[3] ^= s[1];
        s[1] ^= s[2];
        s[0] ^= s[3];
        s[2] ^= t;
        s[3] = s[3].rotate_left(45);
        result
    }

    /// A value from 0 up to `width` (at least 1): the value masked below the highest bit of
    /// `width - 1`, drawn again until it is below `width` (3.3, "the value in a width").
    pub(super) fn below(&mut self, width: u64) -> u64 {
        // A width of 1 shifts every bit out: the mask is 0
        let mask = u64::MAX
            .checked_shr((width - 1).leading_zeros())
            .unwrap_or(0);
        loop {
            let v = self.next_u64() & mask;
            if v < width {
                return v;
            }
        }
    }

    /// A `Double` from 0 up to 1: the high 53 bits over 2^53 (3.3, `NextDouble`).
    pub(super) fn next_double(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// The sequence of `Random` in an isolate: its generator and the seed it was made from, which
/// `RandSeed` reads.
#[derive(Debug, Clone)]
pub(super) struct SystemRandom {
    seed: i64,
    generator: Xoshiro,
}

impl SystemRandom {
    fn new(seed: i64) -> SystemRandom {
        SystemRandom {
            seed,
            generator: Xoshiro::new(seed as u64),
        }
    }
}

/// Why no seed came from the host.
pub(super) enum SeedError {
    /// The host has no source of random numbers: `ENotSupportedException`.
    Absent(RtError),
    /// The source failed: the fatal error (F0001), never a weaker substitute (§8.9).
    Failed(String),
}

impl Isolate {
    /// `RandomOp` (`I108`): `rB` says what (the constants of `bytecode::random_op`), `r(B+1)` is its argument.
    pub(super) fn op_random(&mut self, ra: usize, rb: usize) -> Step {
        let (what, arg) = (self.task.regs[rb], self.task.regs[rb + 1]);
        let value = match what {
            op::DOUBLE => match self.system_random() {
                Ok(r) => f64_slot(r.generator.next_double()),
                Err(e) => return self.seed_error(e),
            },
            op::BELOW => {
                if arg <= 0 {
                    // Before the sequence is touched: an error does not move it
                    return Step::Error(rt(
                        exc::ARGUMENT,
                        format!("MaxValue must be positive, found {arg}"),
                    ));
                }
                match self.system_random() {
                    Ok(r) => r.generator.below(arg as u64) as i64,
                    Err(e) => return self.seed_error(e),
                }
            }
            op::RANDOMIZE => match self.fresh_seed() {
                Ok(seed) => {
                    self.link.system_random = Some(SystemRandom::new(seed as i64));
                    0
                }
                Err(e) => return self.seed_error(e),
            },
            op::SEED => match self.system_random() {
                Ok(r) => r.seed,
                Err(e) => return self.seed_error(e),
            },
            op::SET_SEED => {
                self.link.system_random = Some(SystemRandom::new(arg));
                0
            }
            _ => return Step::Fatal(format!("RandomOp of an unknown kind {what}")),
        };
        self.task.regs[ra] = value;
        Step::Continue
    }

    /// The sequence of `Random`, made from the isolate's seed `q` the first time
    /// (`docs/spec/isolates.md` 15.3).
    fn system_random(&mut self) -> Result<&mut SystemRandom, SeedError> {
        if self.link.system_random.is_none() {
            let q = self.random_seed()?;
            self.link.system_random = Some(SystemRandom::new(q as i64));
        }
        Ok(self
            .link
            .system_random
            .as_mut()
            .expect("made above when there was none"))
    }

    /// 8 bytes from the host's source of random numbers (little-endian), for `Randomize`.
    pub(super) fn fresh_seed(&mut self) -> Result<u64, SeedError> {
        let absent = self.host.absent.random;
        let Some(random) = self.host.random.as_mut() else {
            return Err(SeedError::Absent(host_rt_error(&absent.error(SOURCE))));
        };
        let mut buf = [0; 8];
        random
            .fill(&mut buf)
            .map_err(|e| SeedError::Failed(puy_host::random_failure(&e)))?;
        Ok(u64::from_le_bytes(buf))
    }

    /// What is raised when no seed came from the host. The failure of the source ends the run
    /// with its text as it is, as an extension's fatal error does (`docs/design/crypto.md` 7).
    fn seed_error(&mut self, e: SeedError) -> Step {
        match e {
            SeedError::Absent(e) => Step::Error(e),
            SeedError::Failed(text) => {
                self.ext.raised_fatal = Some(text.clone());
                Step::Fatal(text)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The first values of seed 0 are those `TRandom` gives
    // (`docs/spec/stdlib/Puy.Random/README.md` 3.2), so `Random` follows the same steps.
    #[test]
    fn seed_zero_gives_the_first_values_of_the_spec() {
        let mut g = Xoshiro::new(0);
        let got: Vec<u64> = (0..4).map(|_| g.next_u64()).collect();
        assert_eq!(
            got,
            [
                11091344671253066420,
                13793997310169335082,
                1900383378846508768,
                7684712102626143532
            ]
        );
    }

    // A width of 1 still draws one value, and gives 0 (3.3).
    #[test]
    fn width_one_draws_one_value() {
        let mut a = Xoshiro::new(7);
        let mut b = Xoshiro::new(7);
        assert_eq!(a.below(1), 0);
        b.next_u64();
        assert_eq!(a, b);
    }
}
