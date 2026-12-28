//! The executable `puy-stub` without a bundle attached (`docs/spec/build.md` 7.1).

use std::process::Command;

fn stub(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_puy-stub"))
        .args(args)
        .output()
        .expect("run puy-stub")
}

// `--describe` writes one line of JSON with the version and the target, which `puy build`
// checks; anything else is a usage error.
#[test]
fn describe_and_usage() {
    let out = stub(&["--describe"]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        format!(
            "{{\"schema\":\"puy.stub-description/1\",\"version\":\"{}\",\"target\":\"{}\"{}}}\n",
            env!("CARGO_PKG_VERSION"),
            puy_host::runtime_target(),
            puy_host::runtime_libc().map_or(String::new(), |l| format!(",\"libc\":\"{l}\""))
        )
    );
    let out = stub(&[]);
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(
        String::from_utf8_lossy(&out.stderr).replace("\r\n", "\n"),
        "usage: puy-stub --describe\n\
         note: this is the stub `puy build --compress` makes executables from\n"
    );
}

// The stub of Windows is linked with room after its section table for the sections `puy build`
// adds, as the runtime is (`docs/spec/build.md` 3.1).
#[cfg(windows)]
#[test]
fn windows_stub_has_room_for_the_bundle() {
    use puy_host::payload::pe;
    let exe = std::fs::read(env!("CARGO_BIN_EXE_puy-stub")).expect("read the stub");
    let headers = pe::Headers::parse(&exe).expect("a PE32+ executable");
    let room = pe::room(&exe, &headers);
    assert!(
        room >= pe::ADDED_SECTIONS,
        "room for {room} section headers, {} needed",
        pe::ADDED_SECTIONS
    );
}

// The stub of macOS is linked with the reserved section, all zeros, in its own segment right
// before `__LINKEDIT`, as the runtime is (`docs/spec/build.md` 4.1).
#[cfg(target_os = "macos")]
#[test]
fn macos_stub_has_the_reserved_section() {
    use puy_host::payload::macho;
    let exe = std::fs::read(env!("CARGO_BIN_EXE_puy-stub")).expect("read the stub");
    let headers = macho::Headers::parse(&exe).expect("a 64-bit Mach-O executable");
    let (segment, section) = macho::payload_section(&headers).expect("the reserved section");
    assert_eq!(section.size, macho::RESERVED as u64);
    let start = section.offset as usize;
    assert!(exe[start..start + macho::RESERVED].iter().all(|b| *b == 0));
    let linkedit = headers
        .segment(b"__LINKEDIT\0\0\0\0\0\0")
        .expect("the segment __LINKEDIT");
    assert_eq!(segment.fileoff + segment.filesize, linkedit.fileoff);
    assert_eq!(segment.vmaddr + segment.vmsize, linkedit.vmaddr);
}
