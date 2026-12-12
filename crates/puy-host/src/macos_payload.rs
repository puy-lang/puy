//! The reserved section of the macOS runtime (`docs/spec/build.md` 4.1): the build scripts of
//! `puy-runtime` and of the custom runtimes link it, and `puy build` puts the program in it.

/// The size of the section `__PUY,__payload` the runtime is linked with (one page of arm64), all
/// zeros until a program is attached.
pub const MACOS_PAYLOAD_RESERVED: usize = 0x4000;

/// From a build script: when the target is macOS, links the executables of the package with a
/// page of zeros as the section `__PUY,__payload` (its own segment, which the linker places right
/// before `__LINKEDIT`), and signs them ad hoc on x86_64 too (the linker does on arm64).
pub fn link_macos_payload_section() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("set by cargo"));
    let path = out.join("puy-payload.bin");
    std::fs::write(&path, vec![0u8; MACOS_PAYLOAD_RESERVED]).expect("write the reserved section");
    println!(
        "cargo:rustc-link-arg-bins=-Wl,-sectcreate,__PUY,__payload,{}",
        path.display()
    );
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64") {
        println!("cargo:rustc-link-arg-bins=-Wl,-adhoc_codesign");
    }
}
