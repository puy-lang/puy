//! Native functions called by the Pascal part of `System`.

#[puy_ext::pascal_module(unit = "System.Native")]
pub mod native {
    use puy_ext::prelude::*;

    #[pascal_function]
    pub fn memory_manager_live_block_count(ctx: &mut CallCtx<'_>) -> u32 {
        u32::try_from(ctx.isolate_live_block_count()).unwrap_or(u32::MAX)
    }

    /// The 16 bytes of `TGUID.NewGuid` from the isolate's source of random numbers (never the
    /// OS's GUID functions; `docs/spec/stdlib/System/TGUID.md`). Without a source,
    /// `ENotSupportedException`; a failure of the source is a fatal error (requirements §8.9).
    #[pascal_function]
    pub fn guid_random_bytes(ctx: &mut CallCtx<'_>) -> Result<Vec<u8>, PasError> {
        let mut buf = vec![0; 16];
        ctx.random_fill(&mut buf)?;
        Ok(buf)
    }

    /// The first `Value` within the code units `StartIndex..Last - 1` of `S` (0-based), or -1:
    /// the search of `TStringHelper.IndexOf` and `PosEx` from a position, done in place so that
    /// searching on from each match costs no copy of the rest of `S`
    /// (`docs/spec/stdlib/System/TStringHelper.md`). A range out of `S` is cut to it.
    #[pascal_function]
    pub fn str_find_in(s: PasStr<'_>, value: PasStr<'_>, start_index: i32, last: i32) -> i32 {
        let start = usize::try_from(start_index).unwrap_or(0);
        let end = usize::try_from(last).unwrap_or(0);
        s.find_in(&value, start, end)
            .map_or(-1, |i| i32::try_from(i).expect("a string's length fits in Integer"))
    }

    #[pascal_function]
    pub fn memory_manager_isolate_used(ctx: &mut CallCtx<'_>) -> u64 {
        ctx.isolate_memory().used as u64
    }

    #[pascal_function]
    pub fn memory_manager_live_block_bytes(ctx: &mut CallCtx<'_>) -> u64 {
        ctx.isolate_live_block_bytes() as u64
    }

    /// The milliseconds from 1899-12-30 of a `TDateTime`, `Low(Int64)` outside the years 1 to
    /// 9999: `System.SysUtils.Native`'s, for `TTimeSpan`'s operators with `TDateTime`
    /// (`docs/spec/stdlib/System/TTimeSpan.md` 3.2), which System cannot reach there.
    #[pascal_function]
    pub fn millis_of_date_time(value: f64) -> i64 {
        crate::system_sysutils::native::millis_of_date_time(value)
    }

    /// The `TDateTime` of `millis` (from 1899-12-30, in the range) moved by `ticks` of
    /// `TTimeSpan`, forward or `back`, rounded to the millisecond as `AddMilliseconds` moves a
    /// value; NaN when the result is outside the years 1 to 9999 (the Pascal side raises then).
    #[pascal_function]
    pub fn date_time_shifted(millis: i64, ticks: i64, back: bool) -> f64 {
        crate::system_sysutils::native::shifted_millis(millis, ticks, back)
            .map_or(f64::NAN, crate::system_sysutils::native::date_time_of_millis)
    }
}
