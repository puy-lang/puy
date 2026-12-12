//! Links the application manifest into `puy-stub` on Windows, and on macOS the section
//! `__PUY,__payload` that `puy build --compress` puts the bundle in, as for `puy-runtime`
//! (`docs/spec/build.md` 7.1).

fn main() {
    puy_host::link_windows_manifest();
    puy_host::link_macos_payload_section();
}
