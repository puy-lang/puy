//! Checks `include/puy_extension.h` against the Rust definitions, with the C and C++ compilers of
//! the target (`docs/spec/c-abi.md` chapter 2). Nothing is run: the checks are static assertions
//! generated from the Rust side.
//!
//! The ABI is defined for 64-bit targets only.
#![cfg(target_pointer_width = "64")]

use std::any::type_name;
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::mem::{align_of, offset_of, size_of};
use std::path::{Path, PathBuf};

use puy_ext_abi::*;

const HEADER: &str = include_str!("../include/puy_extension.h");
const RUST: &str = include_str!("../src/lib.rs");

// ---- The Rust side ----

struct Field {
    name: &'static str,
    offset: usize,
    size: usize,
    /// The Rust name of the type.
    ty: &'static str,
}

struct Layout {
    name: &'static str,
    size: usize,
    align: usize,
    fields: Vec<Field>,
}

/// The size and name of the type `F` of a field.
fn field_type<S, F>(_: fn(*const S) -> *const F) -> (usize, &'static str) {
    (size_of::<F>(), type_name::<F>())
}

/// The layout of a type with the listed fields.
macro_rules! layout {
    ($ty:ident { $($field:ident),* $(,)? }) => {
        Layout {
            name: stringify!($ty),
            size: size_of::<$ty>(),
            align: align_of::<$ty>(),
            fields: vec![$({
                // SAFETY: only the address is computed, of a field of the pointer's own type;
                // the function is never called
                let (size, ty) = field_type(|p: *const $ty| unsafe { &raw const (*p).$field });
                Field {
                    name: stringify!($field).trim_start_matches("r#"),
                    offset: offset_of!($ty, $field),
                    size,
                    ty,
                }
            }),*],
        }
    };
}

/// The structures, in the order of the header.
fn structs() -> Vec<Layout> {
    vec![
        layout!(PuyStr { data, len }),
        layout!(PuyValue {
            kind,
            flags,
            u,
            aux
        }),
        layout!(PuyError {
            size,
            extra,
            class_name,
            message,
            value,
            code,
            io_kind
        }),
        layout!(PuyOutcome {
            size,
            reserved,
            value,
            error
        }),
        layout!(PuyIsolate {
            size,
            reserved,
            data
        }),
        layout!(PuyWakerFunctions {
            size,
            reserved,
            clone,
            wake,
            drop
        }),
        layout!(PuyWaker { data, functions }),
        layout!(PuyWait {
            size,
            reserved,
            state,
            poll,
            drop,
            abandoned
        }),
        layout!(PuyFunctionDef {
            name,
            call,
            flags,
            cancel
        }),
        layout!(PuyClassDef {
            name,
            release,
            flags,
            reserved
        }),
        layout!(PuyUnit {
            name,
            source,
            fingerprint,
            functions,
            classes,
            capabilities,
            function_count,
            class_count,
            capability_count,
            reserved
        }),
        layout!(PuyTableUse {
            name,
            revision,
            reserved
        }),
        layout!(PuyExtension {
            size,
            table_size,
            tables,
            table_count,
            unit_count,
            units,
            unit_size,
            function_size,
            class_size,
            reserved,
            isolate_start,
            isolate_end
        }),
        layout!(PuyRuntime {
            size,
            reserved,
            table
        }),
        layout!(PuyLogField {
            key,
            kind,
            reserved,
            u,
            len
        }),
        layout!(PuyLogRecord {
            size,
            level,
            logger,
            message,
            fields,
            field_count,
            reserved
        }),
        layout!(PuyCore {
            size,
            revision,
            mem_alloc,
            mem_realloc,
            mem_free,
            mem_try_alloc,
            mem_try_realloc,
            retain,
            release,
            ref_count,
            call,
            result_new,
            result_free,
            result_read,
            result_value,
            result_error,
            result_wait,
            result_buffer,
            utf16_to_utf8,
            wall_clock,
            random_fill,
            env_get,
            env_set,
            env_list,
            log_enabled,
            log,
            fatal
        }),
        layout!(PuyJob {
            size,
            reserved,
            data,
            run,
            drop
        }),
        layout!(PuyTask {
            size,
            revision,
            spawn,
            set_wait_target,
            offload,
            lane_new,
            lane_run,
            lane_free
        }),
        layout!(PuyFiles {
            size,
            revision,
            open,
            read,
            write,
            seek,
            file_size,
            set_size,
            flush,
            close,
            read_all,
            write_all,
            info,
            list,
            create_dir,
            remove_dir,
            remove_file,
            rename,
            copy,
            set_time,
            set_read_only,
            canonicalize
        }),
    ]
}

/// The unions, each with the structure whose field `u` it is in C.
fn unions() -> Vec<(&'static str, Layout)> {
    vec![
        (
            "PuyValue",
            layout!(PuyValueData {
                i,
                f,
                text,
                units,
                bytes,
                items,
                object,
                r#ref,
                int32s,
                uint32s,
                int64s,
                singles,
                doubles
            }),
        ),
        (
            "PuyLogField",
            layout!(PuyLogFieldData {
                i,
                n,
                f,
                text,
                fields
            }),
        ),
    ]
}

macro_rules! constants {
    ($($name:ident),* $(,)?) => {
        vec![$((stringify!($name), i64::from($name))),*]
    };
}

/// The numeric constants, which have the same names in C.
fn constants() -> Vec<(&'static str, i64)> {
    constants![
        PUY_OK,
        PUY_PENDING,
        PUY_RAISE,
        PUY_RERAISE,
        PUY_HALT,
        PUY_FATAL,
        PUY_REFUSED,
        PUY_NOTHING,
        PUY_NIL,
        PUY_INT,
        PUY_DOUBLE,
        PUY_ASCII,
        PUY_UTF16,
        PUY_UTF8,
        PUY_BYTES,
        PUY_RECORD,
        PUY_ARRAY,
        PUY_OBJECT,
        PUY_NEW_OBJECT,
        PUY_REF,
        PUY_INT32S,
        PUY_UINT32S,
        PUY_INT64S,
        PUY_SINGLES,
        PUY_DOUBLES,
        PUY_EXTRA_NONE,
        PUY_EXTRA_CODE,
        PUY_EXTRA_VALUE,
        PUY_EXTRA_HOST,
        PUY_CALLS_BACK,
        PUY_SUSPENDS,
        PUY_UNWATCHED,
        PUY_CANCEL_DROP,
        PUY_CANCEL_DETACH,
        PUY_CANCEL_COMPLETE,
        PUY_NO_REENTRY,
        PUY_LOG_TRACE,
        PUY_LOG_DEBUG,
        PUY_LOG_INFO,
        PUY_LOG_WARN,
        PUY_LOG_ERROR,
        PUY_FIELD_NULL,
        PUY_FIELD_BOOL,
        PUY_FIELD_INT,
        PUY_FIELD_UINT,
        PUY_FIELD_DOUBLE,
        PUY_FIELD_TEXT,
        PUY_FIELD_GROUP,
        PUY_CORE_REVISION,
        PUY_TASK_REVISION,
        PUY_SPAWN_DETACHED,
        PUY_FILE_REVISION,
        PUY_FILE_READ,
        PUY_FILE_WRITE,
        PUY_FILE_READ_WRITE,
        PUY_FILE_CREATE,
        PUY_SEEK_START,
        PUY_SEEK_CURRENT,
        PUY_SEEK_END,
        PUY_KIND_FILE,
        PUY_KIND_DIRECTORY,
        PUY_KIND_SYMLINK,
        PUY_KIND_OTHER,
        PUY_TIME_CREATED,
        PUY_TIME_ACCESSED,
        PUY_TIME_MODIFIED,
    ]
}

// ---- The C type of a Rust type ----

/// The C++ spelling of the type of a field. `byte` is that of Rust's `u8`, which stands for both
/// `char` (text) and `uint8_t` (bytes; [`type_check`] says which).
fn c_type(rust: &str, byte: &str) -> String {
    let rust = rust.trim();
    if let Some(inner) = rust
        .strip_prefix("core::option::Option<")
        .and_then(|r| r.strip_suffix('>'))
    {
        return c_type(inner, byte);
    }
    if let Some(rest) = rust.strip_prefix("unsafe extern \"C\" fn(") {
        let (params, ret) = rest.split_once(')').expect("a closed parameter list");
        let params: Vec<String> = params
            .split(", ")
            .filter(|p| !p.is_empty())
            .map(|p| c_type(p, byte))
            .collect();
        let ret = ret
            .strip_prefix(" -> ")
            .map_or("void".into(), |r| c_type(r, byte));
        return format!("{ret} (*)({})", params.join(", "));
    }
    if let Some(inner) = rust.strip_prefix("*const ") {
        return format!("const {} *", c_type(inner, byte));
    }
    if let Some(inner) = rust.strip_prefix("*mut ") {
        return format!("{} *", c_type(inner, byte));
    }
    match rust {
        "u8" => byte.into(),
        "u16" => "uint16_t".into(),
        "u32" => "uint32_t".into(),
        "u64" => "uint64_t".into(),
        "i32" => "int32_t".into(),
        "i64" => "int64_t".into(),
        "f32" => "float".into(),
        "f64" => "double".into(),
        "!" | "core::ffi::c_void" => "void".into(),
        _ => match rust.strip_prefix("puy_ext_abi::") {
            Some(name) => name.into(),
            None => panic!("a type without a C counterpart: {rust}"),
        },
    }
}

/// The static assertion that the C++ type `decl` of `what` is that of `rust`. The one field of
/// bytes that are not text is `PuyValue.u.bytes`.
fn type_check(decl: &str, rust: &str, what: &str) -> String {
    let byte = if what == "PuyValue.u.bytes" {
        "uint8_t"
    } else {
        "char"
    };
    let ty = c_type(rust, byte);
    format!("static_assert(std::is_same<{decl}, {ty}>::value, \"the type of {what}\");\n")
}

// ---- Compiling ----

/// The target of this test: `cc` reads it from the environment only in a build script.
fn target() -> String {
    let arch = std::env::consts::ARCH;
    let os = if cfg!(target_os = "macos") {
        "apple-darwin"
    } else if cfg!(all(windows, target_env = "msvc")) {
        "pc-windows-msvc"
    } else if cfg!(windows) {
        "pc-windows-gnu"
    } else if cfg!(target_env = "musl") {
        "unknown-linux-musl"
    } else {
        "unknown-linux-gnu"
    };
    format!("{arch}-{os}")
}

/// Compiles `source` with every warning an error, and fails with what the compiler said.
fn compile(name: &str, source: &str, cpp: bool) {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("header");
    std::fs::create_dir_all(&dir).expect("the directory of the test is writable");
    let file: PathBuf = dir.join(format!("{name}.{}", if cpp { "cpp" } else { "c" }));
    std::fs::write(&file, source).expect("the directory of the test is writable");
    let target = target();
    let compiler = cc::Build::new()
        .cpp(cpp)
        .target(&target)
        .host(&target)
        .opt_level(0)
        .debug(false)
        .cargo_metadata(false)
        .try_get_compiler()
        .unwrap_or_else(|e| panic!("no {} compiler: {e}", if cpp { "C++" } else { "C" }));
    let mut command = compiler.to_command();
    let include = concat!(env!("CARGO_MANIFEST_DIR"), "/include");
    let object = file.with_extension(if cpp { "cpp.o" } else { "c.o" });
    if compiler.is_like_msvc() {
        command
            .args(["/W4", "/WX", if cpp { "/std:c++17" } else { "/std:c11" }])
            .arg(format!("/I{include}"))
            .arg(format!("/Fo{}", object.display()))
            .arg("/c");
    } else {
        command
            .args(["-Wall", "-Wextra", "-Wpedantic", "-Werror"])
            .arg(if cpp { "-std=c++11" } else { "-std=c99" })
            .args(["-I", include, "-o"])
            .arg(&object)
            .arg("-c");
    }
    let output = command
        .arg(&file)
        .output()
        .unwrap_or_else(|e| panic!("cannot run {}: {e}", compiler.path().display()));
    assert!(
        output.status.success(),
        "{} does not compile:\n{}{}",
        file.display(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

/// An assertion that also C99 has: an array of a negative length when it does not hold.
fn c_check(out: &mut String, condition: &str) {
    let n = out.lines().count();
    writeln!(out, "typedef char check_{n}[({condition}) ? 1 : -1];")
        .expect("writing to a String does not fail");
}

// ---- The header as text ----

/// The header without its comments.
fn header_code() -> String {
    let mut out = String::new();
    let mut rest = HEADER;
    while let Some((code, comment)) = rest.split_once("/*") {
        out.push_str(code);
        rest = comment.split_once("*/").expect("a closed comment").1;
    }
    out + rest
}

/// The values of the macros `PUY_…` that take no arguments, by name.
fn header_macros() -> Vec<(String, String)> {
    header_code()
        .lines()
        .filter_map(|l| l.strip_prefix("#define PUY_"))
        .filter_map(|l| l.split_once(' '))
        .filter(|(name, _)| !name.contains('(') && *name != "EXPORT")
        .map(|(name, value)| (format!("PUY_{name}"), value.trim().to_string()))
        .collect()
}

/// The names of the members of the structure `name` in the header, those of its union as `u.…`.
fn header_members(name: &str) -> Vec<String> {
    let code = header_code();
    let start = format!("typedef struct {name} {{");
    let body = code
        .split_once(&start)
        .unwrap_or_else(|| panic!("the header has no structure {name}"))
        .1;
    let body = body
        .split_once(&format!("\n}} {name};"))
        .expect("the end of the structure")
        .0;
    let member = |decl: &str| -> String {
        // `void *(*clone)(void *data)`, or a name at the end
        let name = match decl.split_once("(*") {
            Some((_, rest)) => rest.split(')').next().expect("split gives one part"),
            None => decl
                .rsplit([' ', '*'])
                .next()
                .expect("rsplit gives one part"),
        };
        name.to_string()
    };
    let mut out = Vec::new();
    let mut in_union = Vec::new();
    let mut inside = false;
    for decl in body.split(';').map(str::trim).filter(|d| !d.is_empty()) {
        let decl = match decl.strip_prefix("union {") {
            Some(first) => {
                inside = true;
                first
            }
            None => decl,
        };
        if decl.starts_with('}') {
            inside = false;
            out.push("u".to_string());
        } else if inside {
            in_union.push(format!("u.{}", member(decl)));
        } else {
            out.push(member(decl));
        }
    }
    out.extend(in_union);
    out
}

// ---- The tests ----

// The sizes, offsets, constants and types of the header are those of the Rust definitions.
#[test]
fn header_matches_the_rust_definitions() {
    let mut c = String::from("#include <stddef.h>\n#include \"puy_extension.h\"\n");
    let mut types = String::new();
    for s in structs() {
        let name = s.name;
        c_check(&mut c, &format!("sizeof({name}) == {}", s.size));
        for f in &s.fields {
            c_check(
                &mut c,
                &format!("offsetof({name}, {}) == {}", f.name, f.offset),
            );
            if f.name != "u" {
                let decl = format!("decltype({name}::{})", f.name);
                types += &type_check(&decl, f.ty, &format!("{name}.{}", f.name));
            }
        }
        writeln!(
            types,
            "static_assert(alignof({name}) == {}, \"the alignment of {name}\");",
            s.align
        )
        .expect("writing to a String does not fail");
    }
    for (parent, u) in unions() {
        c_check(&mut c, &format!("sizeof((({parent} *)0)->u) == {}", u.size));
        for f in &u.fields {
            let path = format!("{parent}.u.{}", f.name);
            assert_eq!(f.offset, 0, "{path}");
            let decl = format!("decltype((({parent} *)0)->u.{})", f.name);
            types += &type_check(&decl, f.ty, &path);
        }
    }
    for (name, value) in constants() {
        c_check(&mut c, &format!("{name} == {value}"));
    }
    c_check(&mut c, &format!("PUY_CLASS(3, 5) == {}u", puy_class(3, 5)));
    types += &type_check("PuyFunction", type_name::<PuyFunction>(), "PuyFunction");
    types += &type_check("PuyEntry", type_name::<PuyEntry>(), "PuyEntry");
    types += &type_check(
        &format!("decltype(&{PUY_ENTRY_NAME})"),
        type_name::<PuyEntry>(),
        PUY_ENTRY_NAME,
    );
    types += &type_check("PuyStatus", type_name::<PuyStatus>(), "PuyStatus");

    compile("layout", &c, false);
    compile(
        "layout",
        &format!("#include <type_traits>\n{c}{types}"),
        true,
    );
}

// The lists of this test leave nothing out: the members of the structures and the constants are
// those of the header, in its order, and the header has no constant or structure without a Rust
// one.
#[test]
fn header_and_rust_have_the_same_names() {
    for s in structs() {
        let mut names: Vec<String> = s.fields.iter().map(|f| f.name.to_string()).collect();
        for (parent, u) in unions() {
            if parent == s.name {
                names.extend(u.fields.iter().map(|f| format!("u.{}", f.name)));
            }
        }
        assert_eq!(header_members(s.name), names, "{}", s.name);
    }

    let code = header_code();
    let in_header: BTreeSet<&str> = code
        .lines()
        .filter_map(|l| l.strip_prefix("typedef struct "))
        .filter_map(|l| l.strip_suffix(" {"))
        .collect();
    let listed: BTreeSet<&str> = structs().iter().map(|s| s.name).collect();
    assert_eq!(in_header, listed);
    let in_rust: BTreeSet<&str> = RUST
        .lines()
        .filter_map(|l| l.strip_prefix("pub struct "))
        .filter_map(|l| l.strip_suffix(" {"))
        // Their contents are the runtime's
        .filter(|n| !["PuyResult", "PuyLane"].contains(n))
        .collect();
    assert_eq!(in_rust, listed);

    let mut constants: Vec<(String, String)> = constants()
        .into_iter()
        .map(|(n, v)| (n.to_string(), v.to_string()))
        .collect();
    constants.push(("PUY_CORE_NAME".into(), format!("\"{PUY_CORE_NAME}\"")));
    constants.push(("PUY_TASK_NAME".into(), format!("\"{PUY_TASK_NAME}\"")));
    constants.push(("PUY_FILE_NAME".into(), format!("\"{PUY_FILE_NAME}\"")));
    constants.sort();
    let mut macros = header_macros();
    macros.sort();
    assert_eq!(macros, constants);
    let rust_constants = RUST
        .lines()
        .filter(|l| l.starts_with("pub const PUY_") && !l.contains("PUY_ENTRY_NAME"))
        .count();
    assert_eq!(rust_constants, constants.len());
}

// Every field starts where the one before it ends, and the last ends the structure: no padding
// that a compiler could place otherwise, so the layout is the same on every 64-bit target
// (`docs/spec/c-abi.md` 2.2).
#[test]
fn structures_have_no_padding() {
    for s in structs() {
        let mut end = 0;
        for f in &s.fields {
            assert_eq!(f.offset, end, "{}.{}", s.name, f.name);
            end += f.size;
        }
        assert_eq!(s.size, end, "{}", s.name);
        assert_eq!(s.align, 8, "{}", s.name);
    }
}

// An extension that uses the main parts of the header compiles as C and as C++ without a warning.
#[test]
fn example_extension_compiles_as_c_and_cpp() {
    let example = include_str!("c/example.c");
    compile("example", example, false);
    compile("example", example, true);
}

// A registration table can be a `static` in Rust, as it is in C.
#[test]
fn registration_table_can_be_static() {
    static TABLES: [PuyTableUse; 1] = [PuyTableUse {
        name: PuyStr {
            data: PUY_CORE_NAME.as_ptr(),
            len: PUY_CORE_NAME.len() as u64,
        },
        revision: PUY_CORE_REVISION,
        reserved: 0,
    }];
    static EXTENSION: PuyExtension = PuyExtension {
        size: size_of::<PuyExtension>() as u32,
        table_size: size_of::<PuyTableUse>() as u32,
        tables: TABLES.as_ptr(),
        table_count: 1,
        unit_count: 0,
        units: std::ptr::null(),
        unit_size: size_of::<PuyUnit>() as u32,
        function_size: size_of::<PuyFunctionDef>() as u32,
        class_size: size_of::<PuyClassDef>() as u32,
        reserved: 0,
        isolate_start: None,
        isolate_end: None,
    };
    assert_eq!(EXTENSION.tables, TABLES.as_ptr());
}
