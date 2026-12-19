//! The options of a run as the glue passes them to `puy_start` (`docs/spec/web.md` 3.1): a
//! sequence of records, each a tag (1 byte), the length of its bytes (4 bytes, little-endian)
//! and the bytes.
//!
//! | Tag | Bytes |
//! |---|---|
//! | 1 | an argument of the program (`ParamStr(1)` on), UTF-8 |
//! | 2 | an environment variable, `NAME=VALUE` in UTF-8 |
//! | 3 | the standard input (appended when repeated) |
//! | 4 | the memory limit of the process in bytes, 8 bytes little-endian |

/// The options of a run.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct StartOptions {
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub stdin: Vec<u8>,
    pub memory_limit: Option<usize>,
}

pub const TAG_ARG: u8 = 1;
pub const TAG_ENV: u8 = 2;
pub const TAG_STDIN: u8 = 3;
pub const TAG_MEMORY_LIMIT: u8 = 4;

/// Splits `bytes` into its records, as (tag, bytes): the framing of the options and of the
/// buffers of the Playground's exports (`docs/spec/playground.md` 2). The error says a record
/// was cut short.
pub fn records(mut bytes: &[u8]) -> Result<Vec<(u8, &[u8])>, String> {
    let mut out = Vec::new();
    while let Some((&tag, rest)) = bytes.split_first() {
        let Some((len, rest)) = rest.split_first_chunk::<4>() else {
            return Err("truncated record".into());
        };
        let len = u32::from_le_bytes(*len) as usize;
        if rest.len() < len {
            return Err("truncated record".into());
        }
        let (data, rest) = rest.split_at(len);
        out.push((tag, data));
        bytes = rest;
    }
    Ok(out)
}

/// Appends the record of `tag` and `data` to `out`, as [`records`] reads it.
pub fn write_record(out: &mut Vec<u8>, tag: u8, data: &[u8]) {
    let len = u32::try_from(data.len()).expect("a record holds less than 4 GiB in wasm32");
    out.push(tag);
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(data);
}

/// Reads the records of `bytes`; the error says what is wrong (the glue and the runtime disagree).
pub fn parse(bytes: &[u8]) -> Result<StartOptions, String> {
    let mut o = StartOptions::default();
    let records = records(bytes).map_err(|e| format!("{e} of the options"))?;
    for (tag, data) in records {
        let text = || String::from_utf8_lossy(data).into_owned();
        match tag {
            TAG_ARG => o.args.push(text()),
            TAG_ENV => {
                let t = text();
                let Some((name, value)) = t.split_once('=') else {
                    return Err(format!("environment variable without `=`: {t}"));
                };
                o.env.push((name.to_string(), value.to_string()));
            }
            TAG_STDIN => o.stdin.extend_from_slice(data),
            TAG_MEMORY_LIMIT => {
                let Ok(n) = <[u8; 8]>::try_from(data) else {
                    return Err("the memory limit is not 8 bytes".into());
                };
                o.memory_limit = Some(usize::try_from(u64::from_le_bytes(n)).unwrap_or(usize::MAX));
            }
            _ => return Err(format!("unknown record {tag} of the options")),
        }
    }
    Ok(o)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(tag: u8, data: &[u8]) -> Vec<u8> {
        let mut r = Vec::new();
        write_record(&mut r, tag, data);
        r
    }

    // A record is its tag, the length of its bytes in 4 bytes little-endian and the bytes, and
    // `records` reads back what `write_record` wrote, in order.
    #[test]
    fn records_are_framed_by_tag_and_length() {
        let mut bytes = Vec::new();
        write_record(&mut bytes, 7, b"ab");
        write_record(&mut bytes, 2, b"");
        assert_eq!(bytes, [7, 2, 0, 0, 0, b'a', b'b', 2, 0, 0, 0, 0]);
        assert_eq!(records(&bytes), Ok(vec![(7, &b"ab"[..]), (2, &b""[..])]));
        assert!(records(&bytes[..bytes.len() - 1]).is_err());
    }

    // Every kind of record, in the order the glue writes them; repeated standard input is
    // appended, and an empty sequence is the default.
    #[test]
    fn records_make_the_options() {
        assert_eq!(parse(&[]), Ok(StartOptions::default()));
        let bytes = [
            record(1, b"a b"),
            record(1, "あ".as_bytes()),
            record(2, b"NAME=x=y"),
            record(3, b"line\n"),
            record(3, b"\x00end"),
            record(4, &4096u64.to_le_bytes()),
        ]
        .concat();
        assert_eq!(
            parse(&bytes),
            Ok(StartOptions {
                args: vec!["a b".into(), "あ".into()],
                env: vec![("NAME".into(), "x=y".into())],
                stdin: b"line\n\x00end".to_vec(),
                memory_limit: Some(4096),
            })
        );
    }

    // A record cut short, an unknown tag, a variable without `=` and a limit of the wrong size
    // are errors rather than options read wrong.
    #[test]
    fn malformed_records_are_errors() {
        for (idx, bytes) in [
            vec![1, 5, 0, 0, 0, b'a'],
            vec![1, 0, 0],
            record(9, b""),
            record(2, b"NAME"),
            record(4, &[1, 2, 3]),
        ]
        .into_iter()
        .enumerate()
        {
            assert!(parse(&bytes).is_err(), "{idx}");
        }
    }
}
