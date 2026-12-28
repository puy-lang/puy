//! The description a runtime gives of itself (`docs/spec/build.md` 1.3): what the payload-less
//! `puy-runtime --describe` writes, and the export `puy_describe` of the browser runtime
//! (`docs/spec/web.md` 3.1). `puy build` checks a runtime with it.

use crate::diagnostics::json::JsonWriter;
use crate::ext::ExtensionSet;

/// The description of a runtime for `target` (`native-<OS>-<CPU>`, `wasi` or `web`), built with
/// `profile` (`debug` or `release`), as one line of JSON (`puy.runtime-description/1`): its
/// version, target and profile, the extensions it registers (each unit with its fingerprint, its
/// extension crate as `crate_of` names it, the capabilities it declares and its Pascal
/// declaration) and the fingerprint of the whole set.
pub fn runtime_description(
    target: &str,
    profile: &str,
    extensions: &ExtensionSet,
    crate_of: impl Fn(&str) -> Option<&'static str>,
) -> String {
    // The set's fingerprint: FNV-1a 64 of the units' names and fingerprints, in the order of
    // registration
    let mut listed = String::new();
    for ext in extensions.iter() {
        listed.push_str(&format!("{}\n{:016x}\n", ext.unit, ext.fingerprint));
    }
    let mut w = JsonWriter::new();
    w.begin_object();
    w.field_string("schema", "puy.runtime-description/1");
    w.field_string("version", crate::VERSION);
    w.field_string("target", target);
    if let Some(libc) = puy_host::runtime_libc() {
        w.field_string("libc", libc);
    }
    w.field_string("profile", profile);
    w.field_string(
        "fingerprint",
        &format!("{:016x}", crate::ext::fingerprint(&listed)),
    );
    w.field_array("extensions");
    for ext in extensions.iter() {
        w.begin_object();
        w.field_string("unit", ext.unit);
        w.field_string("fingerprint", &format!("{:016x}", ext.fingerprint));
        w.field_opt_string("crate", crate_of(ext.unit));
        w.field_bool("internal", extensions.is_internal(ext.unit));
        w.field_array("capabilities");
        for capability in ext.capabilities {
            w.string(capability);
        }
        w.end_array().end_field();
        w.field_string("declaration", ext.source);
        w.end_object();
    }
    w.end_array().end_field();
    w.end_object();
    w.finish()
}
