//! The cosine transform of the blocks of a JPEG, 8 by 8 samples, from its definition in ITU-T T.81
//! (A.3.3): done along the columns and then along the rows, with the even and the odd frequencies
//! apart. Only whole numbers, so every target gives the same samples.

/// The bits of the fraction of [`HALF_COSINES`].
const BITS: u32 = 12;

/// `cos(k * pi / 16) / 2` for k from 0 to 8. The first one is also divided by the square root of 2,
/// which the definition asks of the frequency 0 (and which makes it the same as the one of k = 4).
const HALF_COSINES: [i32; 9] = [1448, 2009, 1892, 1703, 1448, 1138, 784, 400, 0];

/// What the frequency `k` adds to the sample `n`.
const fn weight(k: usize, n: usize) -> i32 {
    if k == 0 {
        return HALF_COSINES[0];
    }
    // The cosine of (2n + 1) * k * pi / 16, brought into the first quarter of the circle
    let angle = (2 * n + 1) * k % 32;
    let angle = if angle > 16 { 32 - angle } else { angle };
    if angle > 8 { -HALF_COSINES[16 - angle] } else { HALF_COSINES[angle] }
}

/// By the frequency and the sample.
const WEIGHTS: [[i32; 8]; 8] = {
    let mut weights = [[0; 8]; 8];
    let mut k = 0;
    while k < 8 {
        let mut n = 0;
        while n < 8 {
            weights[k][n] = weight(k, n);
            n += 1;
        }
        k += 1;
    }
    weights
};

type Rows = [[i32; 8]; 8];

fn transpose(rows: &Rows) -> Rows {
    let mut result = [[0; 8]; 8];
    for (y, row) in rows.iter().enumerate() {
        for (x, &value) in row.iter().enumerate() {
            result[x][y] = value;
        }
    }
    result
}

/// The largest coefficient that is told apart: an image of 8 bits has none beyond 2048, and from
/// larger ones the sums could overflow.
const LARGEST: i32 = 4095;

/// Transforms the eight columns at once, and takes `SHIFT` bits off the results. The inner loops
/// go over the columns, which lets the compiler use vectors.
#[inline(always)]
fn inverse_columns<const SHIFT: u32>(input: &Rows) -> Rows {
    let mut output = [[0; 8]; 8];
    // The samples n and 7 - n differ only in the sign of what the odd frequencies add
    for n in 0..4 {
        let mut even = [1 << (SHIFT - 1); 8];
        let mut odd = [0; 8];
        for x in 0..8 {
            // The weights of the frequencies 0 and 4 are the same, up to the sign
            let fourth = if n == 1 || n == 2 { -input[4][x] } else { input[4][x] };
            even[x] += (input[0][x] + fourth) * WEIGHTS[0][0]
                + input[2][x] * WEIGHTS[2][n]
                + input[6][x] * WEIGHTS[6][n];
            odd[x] += input[1][x] * WEIGHTS[1][n]
                + input[3][x] * WEIGHTS[3][n]
                + input[5][x] * WEIGHTS[5][n]
                + input[7][x] * WEIGHTS[7][n];
        }
        for x in 0..8 {
            output[n][x] = (even[x] + odd[x]) >> SHIFT;
            output[7 - n][x] = (even[x] - odd[x]) >> SHIFT;
        }
    }
    output
}

/// The samples of a block from its coefficients, both row by row.
pub fn inverse(coefficients: &[i32; 64]) -> [u8; 64] {
    let mut rows = [[0; 8]; 8];
    for (row, values) in rows.iter_mut().zip(coefficients.as_chunks::<8>().0) {
        *row = values.map(|value| value.clamp(-LARGEST, LARGEST));
    }
    // Three bits of the fraction are kept between the two steps
    let half = transpose(&inverse_columns::<{ BITS - 3 }>(&rows));
    let samples = transpose(&inverse_columns::<{ BITS + 3 }>(&half));
    let mut output = [0; 64];
    for (output, row) in output.as_chunks_mut::<8>().0.iter_mut().zip(&samples) {
        *output = row.map(|sample| (sample + 128).clamp(0, 255) as u8);
    }
    output
}

/// A block of samples or of what is made from them, row by row. The numbers stay below 2^15, and a
/// product of two of 16 bits is much cheaper for the vectors that every x64 has.
pub type Samples = [[i16; 8]; 8];

/// Transforms the eight columns at once, the other way from [`inverse_columns`].
#[inline(always)]
fn forward_columns<const SHIFT: u32>(input: &Samples) -> Samples {
    // The samples n and 7 - n have the same weight, up to the sign for odd frequencies; in the
    // even ones, so do their sums n and 3 - n, up to the sign for 2 and 6
    let row = |n: usize| (&input[n], &input[7 - n]);
    let mut odd = [[0; 8]; 4];
    let mut outer = [[0; 8]; 2];
    let mut inner = [[0; 8]; 2];
    for (n, odd) in odd.iter_mut().enumerate() {
        let (first, last) = row(n);
        for x in 0..8 {
            odd[x] = first[x] - last[x];
        }
    }
    for n in 0..2 {
        let ((first, last), (third, fourth)) = (row(n), row(3 - n));
        for x in 0..8 {
            let (sum, other) = (first[x] + last[x], third[x] + fourth[x]);
            outer[n][x] = sum + other;
            inner[n][x] = sum - other;
        }
    }
    let mut output = [[0; 8]; 8];
    for (k, output) in output.iter_mut().enumerate() {
        let mut sums = [1 << (SHIFT - 1); 8];
        let mut add = |values: &[i16; 8], weight: i32| {
            let weight = weight as i16;
            for x in 0..8 {
                sums[x] += i32::from(values[x]) * i32::from(weight);
            }
        };
        if k % 2 == 1 {
            for n in 0..4 {
                add(&odd[n], WEIGHTS[k][n]);
            }
        } else {
            let pairs = if k % 4 == 0 { &outer } else { &inner };
            for n in 0..2 {
                add(&pairs[n], WEIGHTS[k][n]);
            }
        }
        *output = sums.map(|sum| (sum >> SHIFT) as i16);
    }
    output
}

fn transpose_samples(rows: &Samples) -> Samples {
    std::array::from_fn(|y| std::array::from_fn(|x| rows[x][y]))
}

/// The coefficients, times 8 and row by row, of a block of samples from -128 to 127.
pub fn forward(samples: &Samples) -> [i16; 64] {
    // Three bits of the fraction are kept between the two steps, and in the result
    let half = transpose_samples(&forward_columns::<{ BITS - 3 }>(samples));
    let rows = transpose_samples(&forward_columns::<BITS>(&half));
    let mut output = [0; 64];
    for (output, row) in output.as_chunks_mut::<8>().0.iter_mut().zip(&rows) {
        *output = *row;
    }
    output
}

/// The sample that fills a block whose only coefficient is the one of the frequency 0.
pub fn inverse_flat(coefficient: i32) -> u8 {
    // An eighth of it, rounded
    (((coefficient.clamp(-LARGEST, LARGEST) + 4) >> 3) + 128).clamp(0, 255) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    // The samples are within one step of the definition, computed here with floating point.
    #[test]
    fn follows_the_definition() {
        let mut seed = 7u32;
        for round in 0..100 {
            let mut coefficients = [0i32; 64];
            // A few large coefficients or many small ones, as in real blocks
            let (count, range) = if round % 2 == 0 { (6, 600) } else { (64, 60) };
            for _ in 0..count {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let place = (seed >> 8) as usize % 64;
                coefficients[place] = (seed >> 16) as i32 % (2 * range) - range;
            }
            let samples = inverse(&coefficients);
            for y in 0..8 {
                for x in 0..8 {
                    let cosine = |k: usize, n: usize| {
                        let scale = if k == 0 { 0.5f64.sqrt() } else { 1.0 };
                        let angle = ((2 * n + 1) * k) as f64 * std::f64::consts::PI / 16.0;
                        scale * angle.cos() / 2.0
                    };
                    let sum: f64 = (0..64)
                        .map(|i| f64::from(coefficients[i]) * cosine(i / 8, y) * cosine(i % 8, x))
                        .sum();
                    let expected = (sum + 128.0).clamp(0.0, 255.0);
                    let sample = f64::from(samples[y * 8 + x]);
                    assert!(
                        (sample - expected).abs() <= 1.0,
                        "block {round}, ({x}, {y}): {sample} for {expected}"
                    );
                }
            }
        }
    }

    // The coefficients are close to the definition, computed here with floating point, for noise
    // and for the samples that give each of them its largest value. Most of the difference is
    // from the 12 bits of the cosines, one part in 5000 of a large coefficient.
    #[test]
    fn forward_follows_the_definition() {
        let cosine = |k: usize, n: usize| {
            let scale = if k == 0 { 0.5f64.sqrt() } else { 1.0 };
            scale * (((2 * n + 1) * k) as f64 * std::f64::consts::PI / 16.0).cos() / 2.0
        };
        let mut seed = 7u32;
        for round in 0..192 {
            let samples: Samples = std::array::from_fn(|y| {
                std::array::from_fn(|x| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let sign = weight(round / 8 % 8, y).signum() * weight(round % 8, x).signum();
                    match round / 64 {
                        0 => (seed >> 24) as i16 - 128,
                        1 => if sign < 0 { -128 } else { 127 },
                        _ => if sign < 0 { 127 } else { -128 },
                    }
                })
            });
            let result = forward(&samples);
            for v in 0..8 {
                for u in 0..8 {
                    let expected: f64 = (0..64)
                        .map(|i| f64::from(samples[i / 8][i % 8]) * cosine(v, i / 8) * cosine(u, i % 8))
                        .sum();
                    let value = f64::from(result[v * 8 + u]) / 8.0;
                    assert!(
                        (value - expected).abs() <= 0.4,
                        "block {round}, ({u}, {v}): {value} for {expected}"
                    );
                }
            }
        }
    }

    // The largest coefficients a file can hold, with the signs that add up in one of the samples:
    // nothing overflows (it would panic).
    #[test]
    fn extreme_coefficients_do_not_overflow() {
        for y in 0..8 {
            for x in 0..8 {
                let mut coefficients = [0; 64];
                for (index, value) in coefficients.iter_mut().enumerate() {
                    let sign = weight(index / 8, y).signum() * weight(index % 8, x).signum();
                    *value = if sign < 0 { i32::MIN } else { i32::MAX };
                }
                assert_eq!(inverse(&coefficients)[y * 8 + x], 255, "({x}, {y})");
            }
        }
    }
}
