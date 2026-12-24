//! The orientation in Exif data (`docs/spec/stdlib/Puy.Imaging/Files.md` 2): the TIFF structure
//! that the `eXIf` chunk of a PNG holds, and the APP1 segment of a JPEG after its `Exif` mark.

/// The orientation as the data is stored.
pub const UPRIGHT: i32 = 1;

/// The orientation, 1 to 8. Data that is broken or has none counts as [`UPRIGHT`].
pub fn orientation(tiff: &[u8]) -> i32 {
    read_orientation(tiff).unwrap_or(UPRIGHT)
}

fn read_orientation(tiff: &[u8]) -> Option<i32> {
    const ORIENTATION: u16 = 0x0112;
    const SHORT: u16 = 3;
    const ENTRY: usize = 12;

    let little = match tiff.first_chunk::<4>()? {
        b"II*\0" => true,
        b"MM\0*" => false,
        _ => return None,
    };
    let short = |bytes: &[u8], at: usize| {
        let bytes = *bytes.get(at..)?.first_chunk::<2>()?;
        Some(if little { u16::from_le_bytes(bytes) } else { u16::from_be_bytes(bytes) })
    };
    let first = *tiff.get(4..)?.first_chunk::<4>()?;
    let first = if little { u32::from_le_bytes(first) } else { u32::from_be_bytes(first) };
    let directory = tiff.get(usize::try_from(first).ok()?..)?;
    let count = usize::from(short(directory, 0)?);
    let entry = directory[2..]
        .as_chunks::<ENTRY>()
        .0
        .iter()
        .take(count)
        .find(|entry| short(&entry[..], 0) == Some(ORIENTATION))?;
    // One SHORT, which is at the start of the four bytes of the value
    let one = if little { [1, 0, 0, 0] } else { [0, 0, 0, 1] };
    if short(entry, 2)? != SHORT || entry[4..8] != one {
        return None;
    }
    let value = i32::from(short(entry, 8)?);
    (1..=8).contains(&value).then_some(value)
}
