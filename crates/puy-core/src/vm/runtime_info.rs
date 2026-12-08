//! The runtime information (`docs/spec/stdlib/Puy.Runtime/README.md` 5;
//! `docs/design/logging.md` 7): collected in one place ([`Isolate::runtime_info`]) and written
//! as JSON by [`runtime_info_json`], so that `TRuntime.Snapshot` and `TRuntime.SnapshotJson`
//! give the same values.

use puy_host::{
    IsolateSection, LoggingSection, ProcessSection, RuntimeInfo, RuntimeSection,
    SHUTDOWN_GRACE_SETTING, SettingSource, TlsSection, TlsTrustReplace, byte_count, grace_millis,
    hex,
};

use super::Isolate;
use crate::diagnostics::json::JsonWriter;

impl Isolate {
    /// The runtime information as this isolate sees it now: the process's sections and its own.
    pub fn runtime_info(&mut self) -> RuntimeInfo {
        let mut info = self.process_runtime_info();
        info.isolate = Some(IsolateSection {
            id: i64::try_from(self.link.number).unwrap_or(i64::MAX),
            memory_used: byte_count(Some(self.memory_used())),
            memory_peak: byte_count(Some(self.heap.peak())),
            memory_limit: byte_count(self.heap.limit()),
            tasks: i32::try_from(self.sched.live()).unwrap_or(i32::MAX),
            abandoned_operations: i64::try_from(self.sched.abandoned.len()).unwrap_or(i64::MAX),
        });
        info
    }

    /// The runtime information without the isolate's section (`isolate` is `None`): what the
    /// runtime can still give after a fatal error of the isolate (`docs/spec/stdlib/Puy.Runtime/README.md`
    /// 5.6), from the settings it started with and the host.
    pub fn process_runtime_info(&mut self) -> RuntimeInfo {
        let mut settings = self
            .started_config()
            .map(|c| (*c.settings).clone())
            .unwrap_or_default();
        let started_grace = self.started_config().map(|c| c.shutdown_grace);
        // A value the program changed through the API is the one in effect (`rsApi`)
        let grace = self.handle().shutdown_grace();
        if started_grace.is_some_and(|g| g != grace) {
            settings.set(
                SHUTDOWN_GRACE_SETTING,
                grace_millis(grace).to_string(),
                SettingSource::Api,
            );
        }
        let output = settings
            .get("log-output")
            .map(|row| row.value.clone())
            .unwrap_or_default();
        let memory = self.host.memory.as_deref();
        let process = ProcessSection {
            memory_used: byte_count(memory.and_then(|m| m.current())),
            memory_peak: byte_count(memory.and_then(|m| m.peak())),
            memory_limit: byte_count(memory.and_then(|m| m.limit())),
            isolates: i32::try_from(self.live_isolates()).unwrap_or(i32::MAX),
        };
        let logging = LoggingSection {
            level: self.sched.log.levels.to_string(),
            format: self.sched.log.format.name().into(),
            output,
        };
        RuntimeInfo {
            runtime: RuntimeSection {
                version: crate::VERSION.into(),
                target: puy_host::runtime_target(),
                build: puy_host::runtime_build().into(),
            },
            settings,
            tls: self.tls_section(),
            process,
            isolate: None,
            logging,
        }
    }

    /// The TLS trust of the process, or a section with `available` false where the host has no
    /// TLS.
    fn tls_section(&mut self) -> TlsSection {
        let Some(tls) = self.host.net.as_mut().and_then(|net| net.tls().ok()) else {
            return TlsSection::default();
        };
        let info = tls.trust_info();
        let trust = &info.trust;
        let store = match &trust.replace {
            Some(TlsTrustReplace::Bundled) => "bundled",
            Some(TlsTrustReplace::Certificates(_)) => "replaced",
            None if info.bundled_roots => "bundled",
            None => "os",
        };
        // The runtime settings exclude a fingerprint as a certificate and as a public key
        let mut excluded: Vec<String> = Vec::new();
        for fingerprint in trust
            .excluded_certificates
            .iter()
            .chain(&trust.excluded_public_keys)
        {
            let fingerprint = hex(fingerprint);
            if !excluded.contains(&fingerprint) {
                excluded.push(fingerprint);
            }
        }
        TlsSection {
            available: true,
            store: store.into(),
            added: info.added_fingerprints.iter().map(|f| hex(f)).collect(),
            excluded,
            blocklist_version: info.blocklist_version.clone(),
            blocklist_files: info.blocklist_files.clone(),
        }
    }
}

/// `info` as one line of JSON (`docs/spec/stdlib/Puy.Runtime/README.md` 5.2): the keys are the
/// fields of `TRuntimeSnapshot` in snake_case.
pub fn runtime_info_json(info: &RuntimeInfo) -> String {
    let mut w = JsonWriter::new();
    w.begin_object();
    w.field_string("schema", puy_host::RUNTIME_INFO_SCHEMA);
    let r = &info.runtime;
    w.field_object("runtime")
        .field_string("version", &r.version)
        .field_string("target", &r.target)
        .field_string("build", &r.build)
        .end_object()
        .end_field();
    w.field_array("settings");
    for row in info.settings.iter() {
        w.begin_object()
            .field_string("name", &row.name)
            .field_string("value", &row.value)
            .field_string("source", row.source.name())
            .end_object();
    }
    w.end_array().end_field();
    let t = &info.tls;
    w.field_object("tls")
        .field_bool("available", t.available)
        .field_string("store", &t.store);
    strings(&mut w, "added", &t.added);
    strings(&mut w, "excluded", &t.excluded);
    w.field_string("blocklist_version", &t.blocklist_version);
    strings(&mut w, "blocklist_files", &t.blocklist_files);
    w.end_object().end_field();
    let p = &info.process;
    w.field_object("process")
        .field_number("memory_used", p.memory_used)
        .field_number("memory_peak", p.memory_peak)
        .field_number("memory_limit", p.memory_limit)
        .field_number("isolates", p.isolates)
        .end_object()
        .end_field();
    match &info.isolate {
        Some(i) => {
            w.field_object("isolate")
                .field_number("id", i.id)
                .field_number("memory_used", i.memory_used)
                .field_number("memory_peak", i.memory_peak)
                .field_number("memory_limit", i.memory_limit)
                .field_number("tasks", i.tasks)
                .field_number("abandoned_operations", i.abandoned_operations)
                .end_object()
                .end_field();
        }
        None => {
            w.field_null("isolate");
        }
    }
    let l = &info.logging;
    w.field_object("logging")
        .field_string("level", &l.level)
        .field_string("format", &l.format)
        .field_string("output", &l.output)
        .end_object()
        .end_field();
    w.end_object();
    w.finish()
}

fn strings(w: &mut JsonWriter, key: &str, values: &[String]) {
    w.field_array(key);
    for v in values {
        w.string(v);
    }
    w.end_array().end_field();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> RuntimeInfo {
        let mut settings = puy_host::RuntimeSettings::new();
        settings.set("io-threads", "4", SettingSource::Environment);
        settings.set("shutdown-grace", "250", SettingSource::Api);
        RuntimeInfo {
            runtime: RuntimeSection {
                version: "1.2.3".into(),
                target: "wasi".into(),
                build: "release".into(),
            },
            settings,
            tls: TlsSection {
                available: true,
                store: "os".into(),
                added: vec!["ab".into()],
                excluded: Vec::new(),
                blocklist_version: "v \"1\"".into(),
                blocklist_files: vec!["/etc/a".into(), "/etc/b".into()],
            },
            process: ProcessSection {
                memory_used: 10,
                memory_peak: 20,
                memory_limit: -1,
                isolates: 2,
            },
            isolate: Some(IsolateSection {
                id: 1,
                memory_used: 3,
                memory_peak: 4,
                memory_limit: -1,
                tasks: 1,
                abandoned_operations: 0,
            }),
            logging: LoggingSection {
                level: "info,server=debug".into(),
                format: "text".into(),
                output: "stderr".into(),
            },
        }
    }

    // The JSON has the sections in the order of `TRuntimeSnapshot`, with snake_case keys and
    // escaped strings, on one line.
    #[test]
    fn json_of_every_section() {
        assert_eq!(
            runtime_info_json(&sample()),
            concat!(
                r#"{"schema":"puy.runtime-info/1","#,
                r#""runtime":{"version":"1.2.3","target":"wasi","build":"release"},"#,
                r#""settings":[{"name":"io-threads","value":"4","source":"environment"},"#,
                r#"{"name":"shutdown-grace","value":"250","source":"api"}],"#,
                r#""tls":{"available":true,"store":"os","added":["ab"],"excluded":[],"#,
                r#""blocklist_version":"v \"1\"","blocklist_files":["/etc/a","/etc/b"]},"#,
                r#""process":{"memory_used":10,"memory_peak":20,"memory_limit":-1,"isolates":2},"#,
                r#""isolate":{"id":1,"memory_used":3,"memory_peak":4,"memory_limit":-1,"tasks":1,"#,
                r#""abandoned_operations":0},"#,
                r#""logging":{"level":"info,server=debug","format":"text","output":"stderr"}}"#
            )
        );
    }

    /// An isolate of an empty program, made and not started (as at the start of `puy run`).
    fn isolate() -> Isolate {
        let mut provider = crate::source::MemorySourceProvider::new();
        let options = crate::driver::test_options();
        let out = crate::driver::compile(
            "t.pas",
            b"program T; begin end.".to_vec(),
            &mut provider,
            &options,
        );
        let bytes = out.module.expect("an empty program compiles");
        let module = crate::bytecode::Module::decode(&bytes, crate::VERSION)
            .expect("the module just compiled decodes");
        Isolate::new(
            std::sync::Arc::new(module),
            puy_host::HostSet::empty(),
            super::super::IsolateConfig {
                hash_seed: super::super::HashSeed::Fixed(1),
                extensions: options.extensions,
                ..Default::default()
            },
        )
        .expect("an isolate of an empty program is made")
    }

    // After a fatal error the runtime writes the process's sections only: the same as the
    // isolate's information but for the isolate's section, which is `null` in the JSON.
    #[test]
    fn process_information_has_no_isolate() {
        let mut iso = isolate();
        let process = iso.process_runtime_info();
        assert_eq!(process.isolate, None);
        let full = iso.runtime_info();
        assert_eq!(full.isolate.as_ref().map(|i| i.id), Some(0));
        assert_eq!(process.settings, full.settings);
        assert_eq!(process.logging, full.logging);
        let json = runtime_info_json(&process);
        assert!(json.contains(r#","isolate":null,"logging":"#), "{json}");
        assert!(
            runtime_info_json(&full).contains(r#","isolate":{"id":0,"#),
            "{json}"
        );
    }

    // Where no isolate can be read, its section is `null` (the fatal end of the runtime).
    #[test]
    fn json_without_isolate() {
        let mut info = sample();
        info.isolate = None;
        assert!(
            runtime_info_json(&info).contains(r#","isolate":null,"logging":"#),
            "{}",
            runtime_info_json(&info)
        );
    }
}
