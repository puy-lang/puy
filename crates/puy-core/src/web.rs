//! The pages of the output of `web` from the templates next to the browser runtime: the page of
//! `puy build --target web` (`index.html`; `docs/spec/build.md` 2.9) and the page that opens from
//! `file://` with the runtime and the program in it (`standalone.html`; the Playground's export,
//! `docs/spec/playground.md` 8.3). `puy` and the Playground fill them with these functions.
//!
//! Also the rule of the files of the package's `web/` copied to the folder of each program
//! ([`page_files`]; `docs/spec/build.md` 2.9), which `puy` and the Playground share.

/// The glue in the folder of `web` (`docs/spec/build.md` 2.9).
pub const GLUE: &str = "puy.js";

/// The page in the folder of `web`, made from the template unless `web/` has one.
pub const PAGE: &str = "index.html";

/// The unpacker in the folder of `web --compress` (`docs/spec/build.md` 7.5).
pub const UNPACKER: &str = "puy-stub.wasm";

/// The files of the package's `web/` to copy to the folder of a program (`docs/spec/build.md`
/// 2.9), from [`page_files`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageFiles {
    /// The files to copy to the same paths in the folder, as indexes of the paths given to
    /// [`page_files`], in the order of the bytes of the paths
    pub files: Vec<usize>,
    /// Whether `web/` has `index.html`, which is copied instead of the page from the template
    pub has_page: bool,
}

/// A file of `web/` with the name of a file `puy build` writes for the program (E2515;
/// `docs/spec/build.md` 2.9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameClash {
    /// The path of the file under `web/`
    pub file: String,
    /// The program whose folder would have it
    pub program: String,
}

impl NameClash {
    /// The message of the error.
    pub fn message(&self) -> String {
        format!(
            "`web/{}` has the name of a file `puy build` writes for `{}`",
            self.file, self.program
        )
    }

    /// The note of the error: which names are taken.
    pub fn note(&self) -> String {
        let [wasm, puyc, glue, unpacker] = output_names(&self.program);
        format!(
            "rename it: `{wasm}`, `{puyc}`, `{glue}` and `{unpacker}` are the files of puy, \
             and the page is `{PAGE}`"
        )
    }
}

/// The names of the files of the folder of the program `name` that `puy build` writes and `web/`
/// cannot have (`docs/spec/build.md` 2.9): the runtime, the program, the glue and the unpacker,
/// whether or not `--compress` writes the unpacker.
fn output_names(name: &str) -> [String; 4] {
    [
        format!("{name}.wasm"),
        format!("{name}.puyc"),
        GLUE.to_string(),
        UNPACKER.to_string(),
    ]
}

/// The files of `web/` (`files`: their paths under it, with `/`, in any order) to copy to the
/// folder of the program `name` (`docs/spec/build.md` 2.9): all of them, as they are, and
/// whether one is the page `index.html`.
///
/// A file or a folder at the top of `web/` with the name of a file `puy build` writes there, or
/// of the page but the file `index.html` itself, is a [`NameClash`] (ASCII letters in any case,
/// as a file system may not tell them apart): it would be written over that file, or not be
/// written next to it.
pub fn page_files<S: AsRef<str>>(name: &str, files: &[S]) -> Result<PageFiles, NameClash> {
    let mut taken = output_names(name).to_vec();
    taken.push(PAGE.to_string());
    let mut order: Vec<usize> = (0..files.len()).collect();
    order.sort_by(|&a, &b| files[a].as_ref().cmp(files[b].as_ref()));
    let clash = order.iter().map(|&i| files[i].as_ref()).find(|path| {
        let top = path.split('/').next().unwrap_or(path);
        *path != PAGE && taken.iter().any(|t| t.eq_ignore_ascii_case(top))
    });
    if let Some(file) = clash {
        return Err(NameClash {
            file: file.to_string(),
            program: name.to_string(),
        });
    }
    let has_page = files.iter().any(|f| f.as_ref() == PAGE);
    Ok(PageFiles {
        files: order,
        has_page,
    })
}

/// The page of the program `name` from the template `index.html` (`docs/spec/build.md` 2.9):
/// `{{title}}` is the name as text of HTML, `{{file}}` the name as a part of a URL (each byte but
/// the letters, digits, `-`, `.`, `_` and `~` percent-encoded), which is safe in a string of
/// JavaScript too.
pub fn page(template: &str, name: &str) -> String {
    fill(
        template,
        &[("title", &html_text(name)), ("file", &url_part(name))],
    )
}

/// The page of the program `name` that opens from `file://` (`docs/spec/playground.md` 8.3),
/// from the template `standalone.html`: `{{title}}` is the name as text of HTML, `{{glue}}` the
/// glue `puy.js` (put in a module script of the page), `{{wasm}}`, `{{payload}}` and
/// `{{unpacker}}` the runtime and the program (compressed with Zstandard, or not) and the
/// unpacker `puy-stub.wasm` in Base64 (RFC 4648, without line breaks).
///
/// The glue must not have `<!--`, `<script` or `</script` (in any case), which would end the
/// script or change how the page reads it; the glue of the runtime has none (a test checks it).
pub fn standalone_page(
    template: &str,
    name: &str,
    glue: &str,
    wasm: &[u8],
    payload: &[u8],
    unpacker: &[u8],
) -> String {
    fill(
        template,
        &[
            ("title", &html_text(name)),
            ("glue", glue),
            ("wasm", &base64(wasm)),
            ("payload", &base64(payload)),
            ("unpacker", &base64(unpacker)),
        ],
    )
}

/// `template` with each `{{mark}}` of `values` replaced by its value, in one pass: a value is not
/// read again for marks. Other marks are left as they are.
fn fill(template: &str, values: &[(&str, &str)]) -> String {
    let mut out =
        String::with_capacity(template.len() + values.iter().map(|(_, v)| v.len()).sum::<usize>());
    let mut rest = template;
    while let Some(at) = rest.find("{{") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 2..];
        let found = after.find("}}").and_then(|end| {
            let mark = &after[..end];
            values
                .iter()
                .find(|(m, _)| *m == mark)
                .map(|(_, value)| (end, *value))
        });
        match found {
            Some((end, value)) => {
                out.push_str(value);
                rest = &after[end + 2..];
            }
            None => {
                out.push_str("{{");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// `text` as text of HTML: `&`, `<`, `>`, `"` and `'` as character references.
fn html_text(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// `text` as a part of a URL: each byte but the letters, digits, `-`, `.`, `_` and `~` as `%XX`.
fn url_part(text: &str) -> String {
    let mut out = String::new();
    for &byte in text.as_bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// `bytes` in Base64 (RFC 4648, with padding, without line breaks).
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = u32::from(b[0]) << 16 | u32::from(b[1]) << 8 | u32::from(b[2]);
        // Four groups of 6 bits, from the high end; a missing byte gives `=`
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if i <= chunk.len() {
                out.push(char::from(ALPHABET[(n >> shift & 0x3f) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // The values of RFC 4648 section 10: every length of padding.
    #[test]
    fn base64_test_vectors() {
        for (input, expected) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(input.as_bytes()), expected, "{input}");
        }
        assert_eq!(base64(&[0xfb, 0xff, 0xfe]), "+//+");
    }

    // The page of `puy build`: the title as text of HTML and the file as a part of a URL.
    #[test]
    fn page_escapes_the_name() {
        assert_eq!(
            page(
                "<title>{{title}}</title> {{file}}.wasm {{other}}",
                "a<b&'c d"
            ),
            "<title>a&lt;b&amp;&#39;c d</title> a%3Cb%26%27c%20d.wasm {{other}}"
        );
    }

    // Every file of `web/` is copied, in the order of the bytes of the paths, and `index.html`
    // at the top replaces the page of the template; one in a folder does not.
    #[test]
    fn page_files_copies_everything_and_finds_the_page() {
        let files = page_files(
            "app",
            &[
                "css/site.css",
                "index.html",
                "app/index.html",
                ".well-known/a",
            ],
        )
        .unwrap();
        assert_eq!(
            files,
            PageFiles {
                // `.well-known/a`, `app/index.html`, `css/site.css`, `index.html`
                files: vec![3, 2, 0, 1],
                has_page: true,
            }
        );
        let files = page_files("app", &["sub/index.html", "app.js"]).unwrap();
        assert!(!files.has_page);
    }

    // A file or a folder at the top of `web/` with the name of a file of puy is refused, whatever
    // the case of its letters, and also the unpacker without `--compress` and the page but
    // `index.html` itself; the same name in a folder is copied.
    #[test]
    fn page_files_refuses_the_names_of_the_output() {
        for (file, expected) in [
            (
                "app.wasm",
                "`web/app.wasm` has the name of a file `puy build` writes for `app`",
            ),
            (
                "APP.PUYC",
                "`web/APP.PUYC` has the name of a file `puy build` writes for `app`",
            ),
            (
                "puy.js",
                "`web/puy.js` has the name of a file `puy build` writes for `app`",
            ),
            (
                "puy-stub.wasm",
                "`web/puy-stub.wasm` has the name of a file `puy build` writes for `app`",
            ),
            (
                "app.wasm/x",
                "`web/app.wasm/x` has the name of a file `puy build` writes for `app`",
            ),
            (
                "puy.js/a/b",
                "`web/puy.js/a/b` has the name of a file `puy build` writes for `app`",
            ),
            (
                "Index.html",
                "`web/Index.html` has the name of a file `puy build` writes for `app`",
            ),
            (
                "index.html/a",
                "`web/index.html/a` has the name of a file `puy build` writes for `app`",
            ),
        ] {
            let clash = page_files("app", &["a.css", file]).unwrap_err();
            assert_eq!(clash.message(), expected, "{file}");
        }
        assert_eq!(
            page_files("app", &["puy.js"]).unwrap_err().note(),
            "rename it: `app.wasm`, `app.puyc`, `puy.js` and `puy-stub.wasm` are the files of puy, \
             and the page is `index.html`"
        );
        assert!(page_files("app", &["js/puy.js", "tool.wasm"]).is_ok());
    }

    // The standalone page: the glue and the Base64 go in once, and a mark inside a value is not
    // replaced again.
    #[test]
    fn standalone_page_fills_each_mark_once() {
        let page = standalone_page(
            "{{title}}|{{glue}}|{{wasm}}|{{payload}}|{{unpacker}}|{{",
            "{{glue}}",
            "glue {{title}}",
            b"foo",
            b"fo",
            b"f",
        );
        assert_eq!(page, "{{glue}}|glue {{title}}|Zm9v|Zm8=|Zg==|{{");
    }
}
