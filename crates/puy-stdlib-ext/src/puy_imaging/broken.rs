//! Feeding broken files to the readers: the reader of every format has to give an image or a
//! failure, and never to panic (`docs/design/image.md` 3.6).
//!
//! The tests run a short and always equal series of files. To look for more, set the number of
//! files (and build with optimizations, which keep the checks of `test-opt`):
//!
//! ```sh
//! PUY_IMAGE_FUZZ=5000000 cargo test -p puy-stdlib-ext --profile test-opt broken_files
//! ```

use super::Failure;
use puy_ext::prelude::PasError;
use std::panic::{AssertUnwindSafe, catch_unwind};

/// The files of a run without `PUY_IMAGE_FUZZ`: well under a second for small seeds.
const SHORT_RUN: usize = 4_000;

/// xorshift64
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// A number below `end`, which is not 0.
    fn below(&mut self, end: usize) -> usize {
        (self.next() % end as u64) as usize
    }

    fn byte(&mut self) -> u8 {
        match self.below(4) {
            // The values that lengths and counts go wrong with
            0 => [0, 1, 0x7f, 0x80, 0xff][self.below(5)],
            _ => self.next() as u8,
        }
    }
}

/// Reads files made from `seeds` by a few random changes. `repair` makes the checksums of a
/// changed file right again, so that the changes get past them; it is left out for some files.
///
/// `read` returns the pixels, whose number it has checked against the size in the header.
pub fn feed(
    seeds: &[Vec<u8>],
    repair: impl Fn(&mut [u8]),
    read: impl Fn(&[u8]) -> Result<Vec<u8>, Failure>,
) {
    let files = std::env::var("PUY_IMAGE_FUZZ").map_or(SHORT_RUN, |count| {
        count.parse().expect("PUY_IMAGE_FUZZ is a number of files")
    });
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    let (mut images, mut failures) = (0, 0);
    for index in 0..files {
        let mut file = seeds[random.below(seeds.len())].clone();
        for _ in 0..=random.below(3) {
            change(&mut random, &mut file, seeds);
        }
        if random.below(8) != 0 {
            repair(&mut file);
        }
        match catch_unwind(AssertUnwindSafe(|| read(&file))) {
            Ok(Ok(_)) => images += 1,
            Ok(Err(Failure::Data(_))) => failures += 1,
            Ok(Err(Failure::Raise(PasError::Raise { class, .. }))) => {
                assert_eq!(class, "EOutOfMemory", "file {index}: {file:02x?}");
            }
            Ok(Err(Failure::Raise(error))) => panic!("file {index}: {error:?}: {file:02x?}"),
            Err(_) => panic!("file {index} makes the reader panic: {file:02x?}"),
        }
    }
    // Neither outcome may crowd out the other, or the changes test little
    assert!(images > files / 100, "{images} images of {files} files");
    assert!(failures > files / 100, "{failures} failures of {files} files");
}

fn change(random: &mut Random, file: &mut Vec<u8>, seeds: &[Vec<u8>]) {
    if file.is_empty() {
        return;
    }
    let at = random.below(file.len());
    let count = 1 + random.below(8);
    let end = file.len().min(at + count);
    match random.below(8) {
        0..=2 => file[at] = random.byte(),
        3 => file[at] ^= 1 << random.below(8),
        4 => file.truncate(at),
        5 => drop(file.drain(at..end)),
        6 => {
            let bytes: Vec<u8> = (0..count).map(|_| random.byte()).collect();
            file.splice(at..at, bytes);
        }
        _ => {
            // The end of another file, from about the same place
            let other = &seeds[random.below(seeds.len())];
            file.truncate(at);
            file.extend_from_slice(&other[at.min(other.len())..]);
        }
    }
}
