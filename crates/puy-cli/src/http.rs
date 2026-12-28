//! The HTTP indexes of packages (`docs/spec/packages.md` 6.6): `index.json` and the archives are
//! fetched by a Pascal program embedded in puy (`fetch.pas`, with `Puy.Net.HttpClient`), so that
//! the trust of TLS, the proxies, the redirects and the time limits are the standard library's
//! (`docs/design/packages.md` 6.5). puy runs it in a child process (the hidden command
//! [`COMMAND`]), which writes the results as JSON on its standard output.
//!
//! `index.json` is kept in the cache with its `ETag` and `Last-Modified`, and asked for again
//! with `If-None-Match` and `If-Modified-Since`.

use crate::json::{self, Json};
use std::path::{Path, PathBuf};

/// The hidden command of puy that runs [`PROGRAM`] (`args::Command::Fetch`).
pub const COMMAND: &str = "__fetch";

/// The embedded program (`crate::main` compiles and runs it for [`COMMAND`]).
#[cfg(not(target_os = "wasi"))]
pub const PROGRAM: &str = include_str!("fetch.pas");

/// A file to fetch: the body of a 200 goes to `dest`.
#[cfg_attr(
    target_os = "wasi",
    expect(dead_code, reason = "WASI has no sockets to fetch with")
)]
pub struct Request {
    pub url: String,
    pub dest: PathBuf,
    /// `If-None-Match` (`""` for none)
    pub etag: String,
    /// `If-Modified-Since` (`""` for none)
    pub last_modified: String,
}

/// What came back for a [`Request`].
#[derive(Debug, Clone)]
pub struct Response {
    /// 0 when no response came (`error` says why)
    pub status: u32,
    pub etag: String,
    pub last_modified: String,
    pub error: String,
}

impl Response {
    /// Why there is no body: the error, or the status of the response.
    pub fn failure(&self) -> String {
        if self.status == 0 {
            self.error.clone()
        } else {
            format!("the server answered {}", self.status)
        }
    }
}

/// Fetches `requests` at the same time with the embedded program.
#[cfg(not(target_os = "wasi"))]
pub fn get(requests: &[Request]) -> Result<Vec<Response>, String> {
    use std::process::{Command, Stdio};
    if requests.is_empty() {
        return Ok(Vec::new());
    }
    let exe = crate::own_executable().map_err(|e| {
        format!(
            "cannot run puy to fetch: {}",
            puy_host::HostError::from_io(&e).fixed_text()
        )
    })?;
    let cannot = |e: std::io::Error| {
        format!(
            "cannot run puy to fetch: {}",
            puy_host::HostError::from_io(&e).fixed_text()
        )
    };
    // Four lines a request on the standard input (the command line limits its length), each
    // after `>` so that no line is empty
    let mut input = String::new();
    for r in requests {
        for line in [
            r.url.as_str(),
            &r.dest.to_string_lossy(),
            &r.etag,
            &r.last_modified,
        ] {
            input.push('>');
            input.push_str(&line.replace(['\r', '\n'], " "));
            input.push('\n');
        }
    }
    let mut child = Command::new(exe)
        .arg(COMMAND)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(cannot)?;
    {
        use std::io::Write;
        let mut stdin = child.stdin.take().expect("the standard input is piped");
        // The program reads all of it before it writes anything
        stdin.write_all(input.as_bytes()).map_err(cannot)?;
    }
    let out = child.wait_with_output().map_err(cannot)?;
    let text = String::from_utf8_lossy(&out.stdout);
    let parsed = out
        .status
        .success()
        .then(|| parse_results(text.trim(), requests.len()))
        .flatten();
    parsed.ok_or_else(|| {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let first = stderr.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
        format!("the program that fetches failed: {}", first.trim())
    })
}

/// WASI has no sockets: an HTTP index cannot be used there.
#[cfg(target_os = "wasi")]
pub fn get(_requests: &[Request]) -> Result<Vec<Response>, String> {
    Err("HTTP is not available on this target".to_string())
}

/// The results the program writes: an array of `n` objects.
#[cfg_attr(
    target_os = "wasi",
    expect(dead_code, reason = "WASI has no sockets to fetch with")
)]
fn parse_results(text: &str, n: usize) -> Option<Vec<Response>> {
    let Json::Array(items) = json::parse(text).ok()? else {
        return None;
    };
    if items.len() != n {
        return None;
    }
    items
        .iter()
        .map(|i| {
            let s = |k: &str| i.get(k).and_then(Json::as_str).map(str::to_string);
            let status = match i.get("status")? {
                Json::Number(n) => n.parse().ok()?,
                _ => return None,
            };
            Some(Response {
                status,
                etag: s("etag")?,
                last_modified: s("last_modified")?,
                error: s("error")?,
            })
        })
        .collect()
}

/// How `index.json` of an HTTP index is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndexMode {
    /// The cached copy when there is one; else fetched
    Cached,
    /// Asked for again (with the validators of the cached copy)
    Refresh,
    /// The cached copy only (`--offline`)
    Offline,
}

/// `index.json` as read.
pub struct Index {
    pub bytes: Vec<u8>,
    /// Asked for during this run (fetched, or confirmed by a 304)
    pub checked: bool,
    /// Why the cached copy was used when it could not be asked for
    pub warning: Option<String>,
}

/// The directory of the cache of the HTTP index `url` (`<cache>/index/<hash of the URL>`).
pub fn index_dir(cache: &Path, url: &str) -> PathBuf {
    let hash = crate::archive::sha256_hex(url.as_bytes());
    cache.join("index").join(&hash[..32])
}

/// Reads `index.json` of the HTTP index `url` (ending with `/`) through the cache in `cache`
/// (`docs/spec/packages.md` 6.6).
pub fn index(cache: &Path, url: &str, mode: IndexMode) -> Result<Index, String> {
    let index = read_index(cache, url, mode)?;
    crate::cache::touch_dir(&index_dir(cache, url));
    Ok(index)
}

/// `index` without recording the use of the cache.
fn read_index(cache: &Path, url: &str, mode: IndexMode) -> Result<Index, String> {
    let dir = index_dir(cache, url);
    let file = dir.join("index.json");
    let validators = dir.join("validators");
    let cached = std::fs::read(&file).ok();
    let shown = format!("{url}index.json");
    match (mode, &cached) {
        (IndexMode::Offline | IndexMode::Cached, Some(bytes)) => {
            return Ok(Index {
                bytes: bytes.clone(),
                checked: false,
                warning: None,
            });
        }
        (IndexMode::Offline, None) => {
            return Err(format!(
                "`{shown}` is not in the cache, and the network is not used (`--offline`)"
            ));
        }
        _ => {}
    }
    let (etag, last_modified) = match (&cached, std::fs::read_to_string(&validators)) {
        (Some(_), Ok(text)) => {
            let mut lines = text.lines();
            (
                lines.next().unwrap_or_default().to_string(),
                lines.next().unwrap_or_default().to_string(),
            )
        }
        _ => (String::new(), String::new()),
    };
    let cannot_write = |e: std::io::Error, p: &Path| {
        format!(
            "cannot write `{}`: {}",
            p.display(),
            puy_host::HostError::from_io(&e).fixed_text()
        )
    };
    std::fs::create_dir_all(&dir).map_err(|e| cannot_write(e, &dir))?;
    let tmp = dir.join(format!(
        "index.json.tmp{}",
        crate::temporary::process_number()
    ));
    let result = get(&[Request {
        url: shown.clone(),
        dest: tmp.clone(),
        etag,
        last_modified,
    }])
    .map(|mut r| r.remove(0));
    let fallback = |why: String| match &cached {
        Some(bytes) => Ok(Index {
            bytes: bytes.clone(),
            checked: false,
            warning: Some(format!(
                "cannot fetch `{shown}`: {why}; using the copy in the cache"
            )),
        }),
        None => Err(format!("cannot fetch `{shown}`: {why}")),
    };
    let response = match result {
        Ok(r) => r,
        Err(why) => {
            let _ = std::fs::remove_file(&tmp);
            return fallback(why);
        }
    };
    match (response.status, &cached) {
        (200, _) => {
            let bytes = std::fs::read(&tmp).map_err(|e| {
                let _ = std::fs::remove_file(&tmp);
                format!(
                    "cannot read `{}`: {}",
                    tmp.display(),
                    puy_host::HostError::from_io(&e).fixed_text()
                )
            })?;
            // The old validators go first: a failure below leaves an index without validators,
            // which is asked for without conditions next time
            let _ = std::fs::remove_file(&validators);
            std::fs::rename(&tmp, &file).map_err(|e| {
                let _ = std::fs::remove_file(&tmp);
                cannot_write(e, &file)
            })?;
            let text = format!("{}\n{}\n", response.etag, response.last_modified);
            crate::deps::write_atomically(&validators, text.as_bytes())
                .map_err(|e| cannot_write(e, &validators))?;
            Ok(Index {
                bytes,
                checked: true,
                warning: None,
            })
        }
        (304, Some(bytes)) => {
            let _ = std::fs::remove_file(&tmp);
            Ok(Index {
                bytes: bytes.clone(),
                checked: true,
                warning: None,
            })
        }
        _ => {
            let _ = std::fs::remove_file(&tmp);
            fallback(response.failure())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse_results;

    // The results of the program are read in order; a wrong count is no result.
    #[test]
    fn results_of_the_program() {
        let text = r#"[{"status":200,"etag":"\"a\"","last_modified":"","error":""},{"status":0,"etag":"","last_modified":"","error":"refused"}]"#;
        let r = parse_results(text, 2).expect("two results");
        assert_eq!((r[0].status, r[0].etag.as_str()), (200, "\"a\""));
        assert_eq!(r[1].failure(), "refused");
        assert!(parse_results(text, 3).is_none());
    }
}
