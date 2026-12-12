//! Links the application manifest into `puy-runtime` on Windows, as into `puy`, and on macOS the
//! section `__PUY,__payload` that `puy build` puts the program in (`docs/spec/build.md` 4.1).

fn main() {
    puy_host::link_windows_manifest();
    puy_host::link_macos_payload_section();
}
