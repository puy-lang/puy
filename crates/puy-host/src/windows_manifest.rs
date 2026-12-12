//! The application manifest of the Windows executables (`docs/spec/build.md` 3.4): `puy build`
//! puts it in the executables it makes, and the build scripts of `puy` and `puy-runtime` link
//! it into themselves ([`link_windows_manifest`]), so that a program behaves the same under
//! `puy run` and built.

/// The manifest: always long paths, the UTF-8 code page and Windows 10 and 11 as the supported
/// systems; the per-monitor DPI awareness when `dpi_aware`, and the execution level
/// `requireAdministrator` when `require_admin` (`asInvoker` otherwise).
pub fn windows_manifest(dpi_aware: bool, require_admin: bool) -> String {
    let dpi = if dpi_aware {
        "      <dpiAware xmlns=\"http://schemas.microsoft.com/SMI/2005/WindowsSettings\">true/pm</dpiAware>\n\
         \x20     <dpiAwareness xmlns=\"http://schemas.microsoft.com/SMI/2016/WindowsSettings\">PerMonitorV2</dpiAwareness>\n"
    } else {
        ""
    };
    let level = if require_admin {
        "requireAdministrator"
    } else {
        "asInvoker"
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">\n\
         \x20 <compatibility xmlns=\"urn:schemas-microsoft-com:compatibility.v1\">\n\
         \x20   <application>\n\
         \x20     <supportedOS Id=\"{{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}}\"/>\n\
         \x20   </application>\n\
         \x20 </compatibility>\n\
         \x20 <application xmlns=\"urn:schemas-microsoft-com:asm.v3\">\n\
         \x20   <windowsSettings>\n\
         \x20     <longPathAware xmlns=\"http://schemas.microsoft.com/SMI/2016/WindowsSettings\">true</longPathAware>\n\
         \x20     <activeCodePage xmlns=\"http://schemas.microsoft.com/SMI/2019/WindowsSettings\">UTF-8</activeCodePage>\n\
         {dpi}\
         \x20   </windowsSettings>\n\
         \x20 </application>\n\
         \x20 <trustInfo xmlns=\"urn:schemas-microsoft-com:asm.v3\">\n\
         \x20   <security>\n\
         \x20     <requestedPrivileges>\n\
         \x20       <requestedExecutionLevel level=\"{level}\" uiAccess=\"false\"/>\n\
         \x20     </requestedPrivileges>\n\
         \x20   </security>\n\
         \x20 </trustInfo>\n\
         </assembly>\n"
    )
}

/// For the build scripts of `puy` and `puy-runtime`: links the manifest with the default values
/// (DPI aware, not elevated) into the executables, with the linker of MSVC only (the targets puy
/// is released for). It replaces the manifest the linker would make, execution level included.
pub fn link_windows_manifest() {
    let windows = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    if !(windows && msvc) {
        return;
    }
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("set by cargo"));
    let path = out.join("puy.manifest");
    std::fs::write(&path, windows_manifest(true, false)).expect("write the manifest");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!(
        "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
        path.display()
    );
    println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:NO");
}

#[cfg(test)]
mod tests {
    use super::windows_manifest;

    // The default manifest of an executable (DPI aware, not elevated) is the documented XML.
    #[test]
    fn default_manifest_text() {
        assert_eq!(
            windows_manifest(true, false),
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
      <activeCodePage xmlns="http://schemas.microsoft.com/SMI/2019/WindowsSettings">UTF-8</activeCodePage>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
</assembly>
"#
        );
    }

    // Without DPI awareness the settings leave out both DPI elements; `require_admin` asks for
    // the administrator.
    #[test]
    fn unaware_and_elevated_manifest() {
        let m = windows_manifest(false, true);
        assert!(!m.contains("dpiAware"), "{m}");
        assert!(
            m.contains(
                r#"<requestedExecutionLevel level="requireAdministrator" uiAccess="false"/>"#
            ),
            "{m}"
        );
    }
}
