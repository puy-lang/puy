//! Writes of a part of a `TBytes` to a byte stream of the host (sockets and pipes).

use puy_ext::{ByteStream, BytesArg, CallCtx, HostFuture, PasError};

/// Starts writing the `count` bytes of `bytes` at `offset` to `stream`. A large part that is most
/// of the array is read where it is until the write ends; anything else is copied
/// (`docs/design/host-interface.md` 3.9).
pub(crate) fn write_part(
    ctx: &mut CallCtx<'_>,
    stream: Result<&mut dyn ByteStream, PasError>,
    bytes: BytesArg,
    offset: i32,
    count: i32,
) -> Result<HostFuture<()>, PasError> {
    let data = bytes.get(ctx)?;
    let len = data.len();
    let range = usize::try_from(offset)
        .ok()
        .zip(usize::try_from(count).ok())
        .and_then(|(o, n)| Some(o..o.checked_add(n)?))
        .filter(|range| range.end <= len)
        .ok_or_else(|| {
            PasError::range_error(format!("bytes {offset}..+{count} out of {len} bytes"))
        })?;
    let stream = stream?;
    // Small writes are many: the array is looked up only once for them
    if range.len() < BytesArg::MIN_SHARED {
        return Ok(stream.write(&data[range]));
    }
    if let Some(shared) = bytes.share(ctx, range.clone())? {
        return Ok(stream.write_shared(shared));
    }
    Ok(stream.write(&bytes.get(ctx)?[range]))
}
