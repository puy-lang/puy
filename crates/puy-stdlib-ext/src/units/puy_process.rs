//! The host boundary for `Puy.Process`. The command builder and its public types are Pascal.

#[puy_ext::pascal_module(unit = "Puy.Process.Native")]
pub mod native {
    use std::future::Future;
    use std::sync::Arc;

    use puy_ext::prelude::*;
    use puy_ext::{
        Child, ExitStatus, HostError, HostErrorKind, KillHow, OwnedOsHandle, ProcessUnavailable,
        SpawnSpec, SpawnUser, StdioSpec,
        same_env_name,
    };

    #[pascal_class(name = "TPipeHandle", unit = "Puy.IO.Pipes.Native")]
    pub type PipeHandle = crate::puy_io_pipes::native::PipeHandle;

    #[pascal_class(name = "TOSHandle", unit = "Puy.IO.OSHandle")]
    pub type OsHandle = puy_ext::OsHandle;

    #[pascal_record(name = "TNativeEnvChange")]
    pub struct EnvChange {
        pub name: String,
        pub value: String,
        pub remove: bool,
    }

    #[pascal_record(name = "TNativeExitStatus")]
    pub struct NativeExitStatus {
        pub ready: bool,
        pub signaled: bool,
        pub code: u32,
        pub signal_number: i32,
        pub signal_index: i32,
    }

    impl From<Option<ExitStatus>> for NativeExitStatus {
        fn from(status: Option<ExitStatus>) -> Self {
            let mut result = Self {
                ready: status.is_some(),
                signaled: false,
                code: 0,
                signal_number: 0,
                signal_index: 0,
            };
            match status {
                Some(ExitStatus::Exited(code)) => result.code = code,
                Some(ExitStatus::Signaled(number)) => {
                    result.signaled = true;
                    result.signal_number = number;
                    result.signal_index = signal_index(number);
                }
                None => {}
            }
            result
        }
    }

    // Keep this ordinal in sync with Puy.Signals.TSignal.sigOther.
    const SIG_OTHER_ORDINAL: i32 = 22;

    // Keep this table in the order of Puy.Signals.TSignal. Signal numbers are OS-specific.
    #[cfg(unix)]
    const SIGNAL_NUMBERS: [i32; SIG_OTHER_ORDINAL as usize] = [
        libc::SIGHUP, libc::SIGINT, libc::SIGQUIT, libc::SIGILL, libc::SIGTRAP,
        libc::SIGABRT, libc::SIGBUS, libc::SIGFPE, libc::SIGKILL, libc::SIGUSR1,
        libc::SIGSEGV, libc::SIGUSR2, libc::SIGPIPE, libc::SIGALRM, libc::SIGTERM,
        libc::SIGCHLD, libc::SIGCONT, libc::SIGSTOP, libc::SIGTSTP, libc::SIGTTIN,
        libc::SIGTTOU, libc::SIGWINCH,
    ];
    #[cfg(windows)]
    const SIGNAL_NUMBERS: [i32; 0] = [];
    // The targets without an OS (the browser) have Linux's numbers, which the glue takes
    // (`docs/spec/web.md` 4.8).
    #[cfg(not(any(unix, windows)))]
    const SIGNAL_NUMBERS: [i32; SIG_OTHER_ORDINAL as usize] = LINUX_SIGNAL_NUMBERS;
    #[cfg(any(all(test, target_os = "linux"), not(any(unix, windows))))]
    const LINUX_SIGNAL_NUMBERS: [i32; SIG_OTHER_ORDINAL as usize] = [
        1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 17, 18, 19, 20, 21, 22, 28,
    ];

    fn signal_index(number: i32) -> i32 {
        SIGNAL_NUMBERS.iter().position(|&signal| signal == number)
            .map_or(SIG_OTHER_ORDINAL, |index| index as i32)
    }

    #[pascal_class(name = "TNativeChild")]
    pub struct NativeChild {
        child: Box<dyn Child>,
        pipes: [Option<PipeHandle>; 3],
        new_process_group: bool,
        // Whether a TChildProcess took this child. A spawn whose wait met a deadline or a
        // cancellation completes, and the VM drops its result: nobody could stop that child.
        adopted: bool,
    }

    impl Drop for NativeChild {
        fn drop(&mut self) {
            if !self.adopted {
                // Best effort: the child may have already ended, and there is nobody to tell.
                let _ = self.child.kill(KillHow::Kill, false);
            }
        }
    }

    #[pascal_methods]
    impl NativeChild {
        pub fn pid(&self) -> u32 {
            self.child.pid()
        }

        /// Marks the child as taken by a `TChildProcess`, which lets it outlive the object.
        pub fn adopt(&mut self) {
            self.adopted = true;
        }

        pub fn take_pipe(&mut self, index: i32) -> Option<PipeHandle> {
            self.pipes.get_mut(index as usize).and_then(Option::take)
        }

        #[pascal_function(cancel = "drop", watch = false)]
        pub fn wait(&mut self) -> impl Future<Output = Result<NativeExitStatus, PasError>> + 'static {
            let wait = self.child.wait();
            async move {
                wait.await
                    .map(|status| Some(status).into())
                    .map_err(|err| child_error(&err, "wait for"))
            }
        }

        pub fn try_wait(&mut self) -> Result<NativeExitStatus, PasError> {
            self.child.try_wait().map(Into::into).map_err(|err| child_error(&err, "wait for"))
        }

        pub fn terminate(&mut self, group: bool) -> Result<(), PasError> {
            self.check_group(group, "TerminateGroup")?;
            self.child.kill(KillHow::Terminate, group).map_err(|error| {
                if cfg!(windows) && error.kind == HostErrorKind::Unsupported {
                    PasError::host(&error, format!("cannot terminate child: {}", error.message))
                } else {
                    child_error(&error, "terminate")
                }
            })
        }

        pub fn kill(&mut self, group: bool) -> Result<(), PasError> {
            self.check_group(group, "KillGroup")?;
            self.child.kill(KillHow::Kill, group).map_err(|err| child_error(&err, "kill"))
        }

        pub fn send_signal(&mut self, value: i32, named: bool) -> Result<(), PasError> {
            if cfg!(windows) {
                return Err(PasError::new("ENotSupportedException",
                    "cannot signal child: signals are not supported on Windows"));
            }
            let number = if named {
                if value == SIG_OTHER_ORDINAL {
                    return Err(PasError::argument(
                        "TChildProcess.SendSignal: sigOther has no signal number",
                    ));
                }
                *SIGNAL_NUMBERS.get(value as usize).ok_or_else(|| invalid_signal(value))?
            } else {
                value
            };
            if number < 1 {
                return Err(invalid_signal(number));
            }
            self.child.kill(KillHow::Signal(number), false).map_err(|error| {
                if error.kind == HostErrorKind::InvalidInput {
                    invalid_signal(number)
                } else {
                    child_error(&error, "signal")
                }
            })
        }
    }

    impl NativeChild {
        fn check_group(&self, group: bool, operation: &str) -> Result<(), PasError> {
            if group && !self.new_process_group {
                return Err(PasError::new("EInvalidOperation", format!(
                    "TChildProcess.{operation}: the child was not started in a new process group",
                )));
            }
            Ok(())
        }
    }

    fn invalid_signal(number: i32) -> PasError {
        PasError::argument(format!("TChildProcess.SendSignal: invalid signal number {number}"))
    }

    fn child_error(error: &HostError, operation: &str) -> PasError {
        PasError::host(error, format!("cannot {operation} child: {}", error.fixed_text()))
    }

    fn spawn_error(error: &HostError, program: &str) -> PasError {
        let detail = if error.os_code.is_some() { error.fixed_text() } else { &error.message };
        let message = format!("cannot start `{program}`: {detail}");
        match error.kind {
            HostErrorKind::InvalidInput => PasError::argument(message),
            HostErrorKind::InvalidOperation => PasError::new("EInvalidOperation", message),
            _ => PasError::host(error, message),
        }
    }

    #[pascal_function]
    pub fn check_process_env(name: &str, value: &str) -> Result<(), PasError> {
        puy_ext::check_env_var(name, Some(value))
    }

    /// The standard streams of a child, in the order standard input, output and error.
    #[pascal_record(name = "TNativeStdio")]
    pub struct NativeStdio {
        /// 0 inherit, 1 null, 2 pipe, 3 file, 4 handle, 5 the standard output.
        pub mode: i32,
        pub path: String,
        pub append: bool,
    }

    /// The listeners passed to a child (`TCommand.PassListener`): duplicates of their OS
    /// handles, taken at each start, which the parent's listeners outlive.
    #[pascal_class(name = "TNativeListeners")]
    pub struct NativeListeners {
        handles: Vec<Arc<OwnedOsHandle>>,
    }

    #[pascal_function]
    pub fn new_listeners() -> NativeListeners {
        NativeListeners { handles: Vec::new() }
    }

    #[pascal_methods]
    impl NativeListeners {
        /// Adds a duplicate of the handle a listener lends (`TTcpListener.OSHandle`).
        pub fn add(&mut self, handle: PasObj<OsHandle>) -> Result<(), PasError> {
            let handle = handle.borrow()?;
            #[cfg(not(any(unix, windows)))]
            {
                let _ = handle.raw()?;
                Err(PasError::in_out("cannot pass the listener: this target has no OS handles", 0))
            }
            #[cfg(any(unix, windows))]
            {
                let duplicate = handle.raw()?.get().try_clone_to_owned().map_err(|error| {
                    let error = HostError::from_io(&error);
                    PasError::host(&error, format!("cannot pass the listener: {}", error.fixed_text()))
                })?;
                self.handles.push(Arc::new(duplicate));
                Ok(())
            }
        }
    }

    #[pascal_record(name = "TNativeSpawnOptions")]
    pub struct SpawnOptions {
        pub new_process_group: bool,
        pub kill_on_parent_exit: bool,
        pub user_name: String,
        pub user_by_id: bool,
        pub uid: u32,
        pub gid: u32,
    }

    fn stdio(value: NativeStdio, handle: Option<PasObj<OsHandle>>) -> Result<StdioSpec, PasError> {
        match value.mode {
            0 => Ok(StdioSpec::Inherit),
            1 => Ok(StdioSpec::Null),
            2 => Ok(StdioSpec::Pipe),
            3 => Ok(StdioSpec::File { path: value.path, append: value.append }),
            4 => {
                let handle = handle.ok_or_else(|| PasError::argument("a handed-over stream has no handle"))?;
                let owned = handle.borrow_mut()?.take()
                    .ok_or_else(|| PasError::argument("the handle was not handed over"))?;
                Ok(StdioSpec::Handle(Arc::new(owned)))
            }
            5 => Ok(StdioSpec::Stdout),
            _ => Err(PasError::argument("invalid child standard stream")),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_spec(
        ctx: &mut CallCtx<'_>,
        program: &str,
        args: Vec<String>,
        changes: Vec<EnvChange>,
        clear_env: bool,
        dir: &str,
        stdio: [NativeStdio; 3],
        handles: [Option<PasObj<OsHandle>>; 3],
        options: SpawnOptions,
        listeners: Option<PasObj<NativeListeners>>,
    ) -> Result<SpawnSpec, PasError> {
        // Report the missing capability before consulting the environment.
        ctx.host().process()?;
        let ignore_case = ctx.host().env.as_deref().is_some_and(|env| env.ignores_case());
        let mut env = if clear_env { Vec::new() } else { ctx.env_vars()? };
        for change in changes {
            env.retain(|(name, _)| !same_env_name(name, &change.name, ignore_case));
            if !change.remove {
                env.push((change.name, change.value));
            }
        }
        let [input, output, error] = stdio;
        let [input_handle, output_handle, error_handle] = handles;
        let user = if options.user_by_id {
            Some(SpawnUser::Id { uid: options.uid, gid: options.gid })
        } else {
            (!options.user_name.is_empty()).then_some(SpawnUser::Name(options.user_name))
        };
        Ok(SpawnSpec {
            program: program.to_owned(),
            args,
            env,
            dir: (!dir.is_empty()).then(|| dir.to_owned()),
            stdio: [
                self::stdio(input, input_handle)?,
                self::stdio(output, output_handle)?,
                self::stdio(error, error_handle)?,
            ],
            new_process_group: options.new_process_group,
            kill_on_parent_exit: options.kill_on_parent_exit,
            user,
            listeners: match listeners {
                Some(listeners) => listeners.borrow()?.handles.clone(),
                None => Vec::new(),
            },
        })
    }

    #[pascal_function(cancel = "complete")]
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_child(
        ctx: &mut CallCtx<'_>,
        program_name: &str,
        args: Vec<String>,
        changes: Vec<EnvChange>,
        clear_env: bool,
        dir: &str,
        stdio: Vec<NativeStdio>,
        input_handle: Option<PasObj<OsHandle>>,
        output_handle: Option<PasObj<OsHandle>>,
        error_handle: Option<PasObj<OsHandle>>,
        options: SpawnOptions,
        listeners: Option<PasObj<NativeListeners>>,
    ) -> impl Future<Output = Result<NativeChild, PasError>> + 'static {
        let handles = [input_handle, output_handle, error_handle];
        let new_process_group = options.new_process_group;
        let started = stdio.try_into()
            .map_err(|_| PasError::argument("a child needs three standard streams"))
            .and_then(|stdio| spawn_spec(ctx, program_name, args, changes, clear_env, dir, stdio, handles, options, listeners))
            .and_then(|spec| Ok(ctx.host().process()?.spawn(&spec)));
        let program = program_name.to_owned();
        ctx.set_wait_target(&program);
        async move {
            let mut child = started?.await.map_err(|err| spawn_error(&err, &program))?;
            let pipes = child.stdio().map(|pipe| pipe.map(PipeHandle::new));
            Ok(NativeChild { child, pipes, new_process_group, adopted: false })
        }
    }

    /// Why the runtime has no `Process`, when it says so itself (a page of the browser); else empty.
    #[pascal_function]
    pub fn process_unavailable(ctx: &mut CallCtx<'_>) -> String {
        ctx.host().extras.get::<ProcessUnavailable>().map_or_else(String::new, |reason| reason.0.clone())
    }

    /// `TProcesses.ReapOrphans`: false without the host's `Process`.
    #[pascal_function]
    pub fn reaps_orphans(ctx: &mut CallCtx<'_>) -> bool {
        ctx.host().process.as_deref_mut().is_some_and(|process| process.reaps_orphans())
    }

    #[pascal_function]
    pub fn set_reap_orphans(ctx: &mut CallCtx<'_>, on: bool) -> Result<(), PasError> {
        ctx.host().process()?.reap_orphans(on).map_err(|error| process_error(&error, "reap orphans"))
    }

    #[pascal_function]
    pub fn become_subreaper(ctx: &mut CallCtx<'_>) -> Result<(), PasError> {
        ctx.host().process()?.become_subreaper()
            .map_err(|error| process_error(&error, "become a subreaper"))
    }

    /// An unsupported operation keeps the host's message, which says what is missing.
    fn process_error(error: &HostError, operation: &str) -> PasError {
        if error.kind == HostErrorKind::Unsupported {
            PasError::host(error, error.message.clone())
        } else {
            PasError::host(error, format!("cannot {operation}: {}", error.fixed_text()))
        }
    }

    #[cfg(all(test, unix))]
    mod tests {
        use super::*;

        // Each named signal has the same Pascal ordinal when read back from the OS number.
        #[test]
        fn signal_numbers_round_trip() {
            for (index, &number) in SIGNAL_NUMBERS.iter().enumerate() {
                assert_eq!(signal_index(number), index as i32, "{index}: {number}");
            }
        }

        // The table of the targets without an OS is the one libc gives on Linux.
        #[cfg(target_os = "linux")]
        #[test]
        fn targets_without_an_os_have_the_numbers_of_linux() {
            assert_eq!(LINUX_SIGNAL_NUMBERS, SIGNAL_NUMBERS);
        }
    }
}
