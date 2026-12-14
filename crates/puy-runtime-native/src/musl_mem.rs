//! `memcpy` and `memmove` for the musl builds on x86_64 (the Linux release binaries).
//!
//! musl's own versions copy with `rep movsq` and finish the last bytes one `movsb` at a time,
//! which costs tens of nanoseconds even for a copy of a few bytes. The VM copies short strings
//! millions of times, so the string benchmarks ran up to 1.8 times slower than with glibc
//! (`docs/notes/benchmark-m5g/M5-384.md`). These versions copy up to 64 bytes with a few
//! overlapping loads and stores (all loads before the stores), and longer blocks with
//! `rep movsb`, which the CPU runs as a fast string copy. A 16-byte loop for 65 to 256 bytes was
//! no faster and made `channels` about 3.6% slower.
//!
//! The linker takes these definitions before it searches musl's `libc.a`, so musl's `memcpy.o`
//! and `memmove.o` are not linked at all (`memmove.o` jumps into a hidden symbol of `memcpy.o`,
//! which is why both are replaced). They are written in assembly so that the optimizer cannot
//! turn a copy loop back into a call to `memcpy`.

core::arch::global_asm!(
    ".text",
    ".p2align 6",
    // Marks where the replacements start and end, so that a test can check that the linker
    // picked them and not musl's.
    ".globl puy_musl_mem_start",
    "puy_musl_mem_start:",
    ".globl memcpy",
    ".type memcpy,@function",
    "memcpy:",
    "    mov rax, rdi",
    "    cmp rdx, 16",
    "    ja 3f",
    "    cmp rdx, 8",
    "    jb 1f",
    // 8..=16 bytes: two overlapping 8-byte moves.
    "    mov rcx, [rsi]",
    "    mov r8, [rsi + rdx - 8]",
    "    mov [rdi], rcx",
    "    mov [rdi + rdx - 8], r8",
    "    ret",
    "1:",
    "    cmp rdx, 4",
    "    jb 2f",
    // 4..=7 bytes: two overlapping 4-byte moves.
    "    mov ecx, [rsi]",
    "    mov r8d, [rsi + rdx - 4]",
    "    mov [rdi], ecx",
    "    mov [rdi + rdx - 4], r8d",
    "    ret",
    "2:",
    // 0..=3 bytes: the first, the middle and the last byte.
    "    test rdx, rdx",
    "    jz 9f",
    "    movzx ecx, byte ptr [rsi]",
    "    movzx r8d, byte ptr [rsi + rdx - 1]",
    "    cmp rdx, 2",
    "    jbe 7f",
    "    movzx r9d, byte ptr [rsi + 1]",
    "    mov [rdi + 1], r9b",
    "7:",
    "    mov [rdi], cl",
    "    mov [rdi + rdx - 1], r8b",
    "9:",
    "    ret",
    "3:",
    "    cmp rdx, 32",
    "    ja 4f",
    // 17..=32 bytes: two overlapping 16-byte moves.
    "    movups xmm0, [rsi]",
    "    movups xmm1, [rsi + rdx - 16]",
    "    movups [rdi], xmm0",
    "    movups [rdi + rdx - 16], xmm1",
    "    ret",
    "4:",
    "    cmp rdx, 64",
    "    ja 5f",
    // 33..=64 bytes: four overlapping 16-byte moves.
    "    movups xmm0, [rsi]",
    "    movups xmm1, [rsi + 16]",
    "    movups xmm2, [rsi + rdx - 32]",
    "    movups xmm3, [rsi + rdx - 16]",
    "    movups [rdi], xmm0",
    "    movups [rdi + 16], xmm1",
    "    movups [rdi + rdx - 32], xmm2",
    "    movups [rdi + rdx - 16], xmm3",
    "    ret",
    "5:",
    // Longer: the CPU's fast string copy (byte by byte from the front as far as the result is
    // concerned, so a forward memmove may overlap).
    "    mov rcx, rdx",
    "    rep movsb",
    "    ret",
    ".size memcpy, . - memcpy",
    "",
    ".p2align 4",
    ".globl memmove",
    ".type memmove,@function",
    "memmove:",
    // Up to 64 bytes memcpy loads everything before it stores, so any overlap is fine.
    "    cmp rdx, 64",
    "    jbe memcpy",
    // A destination below the source, or no overlap: memcpy copies from the front.
    "    mov rax, rdi",
    "    sub rax, rsi",
    "    cmp rax, rdx",
    "    jae memcpy",
    // The destination overlaps the source from above: copy 16 bytes at a time from the back,
    // then the first 16 bytes (loaded first).
    "    mov rax, rdi",
    "    movups xmm1, [rsi]",
    "    lea rsi, [rsi + rdx]",
    "    lea rcx, [rdi + rdx]",
    "1:",
    "    sub rsi, 16",
    "    sub rcx, 16",
    "    movups xmm0, [rsi]",
    "    movups [rcx], xmm0",
    "    sub rdx, 16",
    "    cmp rdx, 16",
    "    ja 1b",
    "    movups [rdi], xmm1",
    "    ret",
    ".size memmove, . - memmove",
    ".globl puy_musl_mem_end",
    "puy_musl_mem_end:",
);

#[cfg(test)]
mod tests {
    use std::ffi::c_void;
    use std::hint::black_box;

    unsafe extern "C" {
        fn memcpy(dst: *mut c_void, src: *const c_void, n: usize) -> *mut c_void;
        fn memmove(dst: *mut c_void, src: *const c_void, n: usize) -> *mut c_void;
        fn puy_musl_mem_start();
        fn puy_musl_mem_end();
    }

    // Checks that the `memcpy` and `memmove` the linker picked are the ones defined in this
    // module, not musl's (which also copy correctly, so the other tests would still pass).
    #[test]
    fn linker_picks_these_definitions() {
        type Copy = unsafe extern "C" fn(*mut c_void, *const c_void, usize) -> *mut c_void;
        type Marker = unsafe extern "C" fn();
        let start = puy_musl_mem_start as Marker as usize;
        let end = puy_musl_mem_end as Marker as usize;
        for (name, f) in [("memcpy", memcpy as Copy), ("memmove", memmove as Copy)] {
            let addr = f as usize;
            assert!(
                (start..end).contains(&addr),
                "{name} at {addr:#x}, not in {start:#x}..{end:#x}"
            );
        }
    }

    // Lengths around every boundary of the copy paths (4, 8, 16, 32, 64) and long ones.
    fn lengths() -> impl Iterator<Item = usize> {
        (0..=300).chain([511, 512, 513, 4096, 4099])
    }

    fn pattern(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i * 7 + 3) as u8).collect()
    }

    // The expected buffer, built byte by byte so that it does not go through the functions
    // under test: `orig` with `n` bytes taken from `from[src_off..]` placed at `dst_off`.
    fn expected(orig: &[u8], from: &[u8], src_off: usize, dst_off: usize, n: usize) -> Vec<u8> {
        (0..orig.len())
            .map(|i| {
                if (dst_off..dst_off + n).contains(&i) {
                    from[src_off + i - dst_off]
                } else {
                    orig[i]
                }
            })
            .collect()
    }

    // Copies between separate buffers at several alignments: exactly `n` bytes change, the bytes
    // around them stay, and the destination is returned.
    #[test]
    fn memcpy_copies_exactly_n_bytes() {
        for n in lengths() {
            for (src_off, dst_off) in [(0, 0), (1, 0), (0, 3), (5, 7), (8, 15)] {
                let src = pattern(n + 32);
                let mut dst = vec![0xEEu8; n + 32];
                let want = expected(&dst, &src, src_off, dst_off, n);
                let d = unsafe { dst.as_mut_ptr().add(dst_off) }.cast::<c_void>();
                let s = unsafe { src.as_ptr().add(src_off) }.cast::<c_void>();
                let p = unsafe { memcpy(black_box(d), s, black_box(n)) };
                assert_eq!(p, d, "n={n}");
                assert!(dst == want, "n={n} src_off={src_off} dst_off={dst_off}");
            }
        }
    }

    // Moves within one buffer with the destination below, equal to and above the source, at
    // distances shorter and longer than one 16-byte block: the result is as if the source had
    // been copied out first.
    #[test]
    fn memmove_handles_overlap_both_ways() {
        let base: usize = 320;
        for n in lengths() {
            for delta in [-300isize, -17, -16, -9, -1, 0, 1, 8, 15, 16, 31, 300] {
                let dst_off = base
                    .checked_add_signed(delta)
                    .expect("delta is above -base");
                let mut buf = pattern(n + 2 * base);
                let want = expected(&buf, &buf, base, dst_off, n);
                let d = unsafe { buf.as_mut_ptr().add(dst_off) }.cast::<c_void>();
                let s = unsafe { buf.as_ptr().add(base) }.cast::<c_void>();
                let p = unsafe { memmove(black_box(d), s, black_box(n)) };
                assert_eq!(p, d, "n={n}");
                assert!(buf == want, "n={n} delta={delta}");
            }
        }
    }
}
