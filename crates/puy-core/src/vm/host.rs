//! Calls to host functions (`docs/design/vm.md` 3.10, `docs/design/extensions.md` 3.7,
//! `docs/spec/bytecode.md` 2.5, 2.6).
//!
//! Every suspendable call takes one path, whatever it calls: the host returns a
//! [`HostFuture`], which is polled once at once; a result that is ready goes to where the call
//! said ([`Deliver`]) as a VM value, and a call that is not done yet is kept by the task as a
//! [`Pending`] call (its result made into an owned [`Value`], its failure a [`PasError`]) and
//! polled again when the task runs again. Writing out standard output, `Console.WriteError`, the
//! bytes of the input buffer and the suspendable functions of extensions (`ext.rs`) go this way.
//! A synchronous call hands its result to the same delivery.

use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

use puy_ext::{CancelMode, PasError, Value};
use puy_host::{Console, HostFuture, HostSet, OutStream};

use super::ext::CallWait;
use super::heap::{OutOfMemory, PStr};
use super::task::{HostCall, HostWait, Pending, Watch};
use super::{Extra, HostFn, Isolate, PollError, RtError, Slot, Step, oom, rt};
use crate::bytecode::MAX_STRING_LEN;
use crate::bytecode::exc;

/// The message of a suspendable call that would wait inside a callback from an extension
/// (`docs/spec/extensions.md` 5.2).
pub(super) const WAIT_IN_CALLBACK: &str = "cannot wait inside a callback from an extension";

/// Where the result of a host call goes once it is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Deliver {
    /// Nowhere (a write).
    Drop,
    /// Into a register (absolute position), letting go of what it held; [`HostValue::Nothing`]
    /// leaves the register as it is (`docs/spec/bytecode.md` 2.5).
    Reg(u32),
    /// Into the input buffer (`input.rs`).
    Input,
    /// The result of the extension function `index`, into register `reg` (`ext.rs`).
    Ext { reg: u32, index: u32 },
}

/// The future of a host call made into one of [`Value`], to be kept by a task.
struct Erased<T>(HostFuture<T>);

impl<T: Into<Value>> Future for Erased<T> {
    type Output = Result<Value, PasError>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.0
            .as_mut()
            .poll(cx)
            .map(|r| r.map(Into::into).map_err(PasError::from))
    }
}

/// Starts writing `bytes` to the console, `in_place` where nothing else can run until it is
/// written (`Console::write_in_place`).
pub(super) fn write_console(
    console: &mut dyn Console,
    in_place: bool,
    stream: OutStream,
    bytes: &[u8],
) -> HostFuture<()> {
    if in_place {
        console.write_in_place(stream, bytes)
    } else {
        console.write(stream, bytes)
    }
}

impl Isolate {
    /// `CallHost` (`docs/spec/bytecode.md` 2.5): the host function `index` with its argument in
    /// register `dst` (absolute position). `pc` is the instruction, `next` the one after it; the
    /// frame goes on at `next` when the call is done (now, or when the task waited for it).
    pub(super) fn call_host(&mut self, index: usize, dst: u32, pc: u32, next: u32) -> Step {
        let kind = self.host_table[index];
        match kind {
            HostFn::ConsoleWrite => {
                let text = try_oom!(get_str!(self.heap, self.task.regs[dst as usize]).to_utf8());
                self.write_out(text.as_bytes(), next)
            }
            HostFn::ConsoleWriteError => {
                let text = try_oom!(get_str!(self.heap, self.task.regs[dst as usize]).to_utf8());
                self.write_err(text.as_bytes(), pc, next)
            }
            HostFn::EnvGet => {
                let name = try_oom!(get_str!(self.heap, self.task.regs[dst as usize]).to_utf8());
                // The isolate's own changes first, then the host's `Env` (none: unset)
                let value = match self.env.get(&mut self.host, &name) {
                    Ok(v) => v,
                    Err(e) => return self.ext_failure(PasError::from(e), None),
                };
                // An unset variable is `''`; the value takes the place of the name
                let value = Value::Str(value.unwrap_or_default());
                self.host_done(Ok(value), Deliver::Reg(dst), next)
            }
        }
    }

    /// Writes out the standard output buffer through the host and goes on at `resume_pc` once it
    /// is written (at once when the buffer is empty or there is no `Console`; §9.5).
    pub(super) fn flush_out(&mut self, resume_pc: u32) -> Step {
        // A callback from an extension cannot wait: the host takes the bytes in place
        let in_place = self.ext_depth() > 0;
        match self.host_call(|iso| iso.take_stdout(in_place)) {
            Some(fut) => self.await_host(fut, Deliver::Drop, resume_pc, "Console.Write"),
            None => {
                self.set_pc(resume_pc);
                Step::Continue
            }
        }
    }

    /// Appends `bytes` to the standard output buffer and writes it out if `stdout_buffering` says
    /// so (`Write` / `WriteLn` and the output stream); goes on at `next` once it is written.
    pub(super) fn write_out(&mut self, bytes: &[u8], next: u32) -> Step {
        if let Err(e) = self.write_stdout(bytes) {
            return Step::Error(e);
        }
        if self.stdout_due(bytes) {
            return self.flush_out(next);
        }
        self.set_pc(next);
        Step::Continue
    }

    /// Writes `bytes` to standard error at once, after writing out the standard output buffer
    /// (`ErrOutput` and the error stream; dropped without a `Console`). If writing out standard
    /// output waits, the instruction at `pc` runs again once it is written, and finds the buffer
    /// empty; the frame goes on at `next` once `bytes` is written.
    pub(super) fn write_err(&mut self, bytes: &[u8], pc: u32, next: u32) -> Step {
        match self.flush_out(pc) {
            Step::Continue => {}
            step => return step,
        }
        let in_place = self.ext_depth() > 0;
        let fut = self.host_call(|iso| {
            let console = iso.host.console.as_deref_mut()?;
            Some(write_console(console, in_place, OutStream::Stderr, bytes))
        });
        let Some(fut) = fut else {
            self.set_pc(next);
            return Step::Continue;
        };
        self.await_host(fut, Deliver::Drop, next, "Console.WriteError")
    }

    /// Asks the host for more input; the instruction at `pc` runs again once it is in the buffer
    /// (`input.rs`). Standard output is written out before reading
    /// (`docs/spec/semantics.md` 6.1); if that waits, the instruction runs again once it is
    /// written, and asks then.
    pub(super) fn request_input(&mut self, pc: u32) -> Step {
        match self.flush_out(pc) {
            Step::Continue => {}
            step => return step,
        }
        let Some(fut) = self.host_call(Isolate::stdin_read) else {
            let kind = puy_ext::io_error_kind(self.host.absent.console.error("Console.Read").kind);
            return Step::Error(RtError {
                class: exc::NOT_SUPPORTED,
                message: "not supported on this target: Console.Read".into(),
                extra: Extra::Host { code: 0, kind },
            });
        };
        // A deadline stops the wait at once: the read goes on, owned by the isolate, and its
        // bytes are for the next read (`docs/spec/tasks.md` 11.1). The read waits for a person
        // or a peer (a terminal, a pipe), so the warning of a long operation does not watch it
        // (`docs/spec/tasks.md` 5.5)
        let wait = CallWait {
            unwatched: true,
            ..CallWait::default()
        };
        self.await_host_mode(
            fut,
            Deliver::Input,
            pc,
            "Console.Read",
            CancelMode::Drop,
            wait,
        )
    }

    /// The offset of the local time from UTC in seconds at the instant `nanos` (`LocalOffset`,
    /// `I118`): 0 when the host cannot tell (UTC). Without a clock, `ENotSupportedException`.
    pub(super) fn local_offset(host: &mut HostSet, nanos: i64) -> Result<i32, RtError> {
        let absent = host.absent.clock;
        match host.clock.as_mut() {
            Some(clock) => match clock.local_offset(nanos) {
                Ok(offset) => Ok(offset.unwrap_or(0)),
                Err(e) => Err(host_rt_error(&e)),
            },
            None => Err(host_rt_error(&absent.error("the clock"))),
        }
    }

    /// The path of every suspendable host call: polls `fut` once; if it is done, delivers the
    /// result and goes on at `resume_pc`; if not, the task keeps it and the run waits
    /// ([`Isolate::poll_pending`] polls it again). A failure leaves `pc` at the instruction, so
    /// that the exception is reported there. `operation` names the call in the warning of a
    /// long operation; the VM's own calls complete before a deadline raises
    /// (`docs/spec/tasks.md` 3).
    pub(super) fn await_host<T: Into<Value> + 'static>(
        &mut self,
        fut: HostFuture<T>,
        deliver: Deliver,
        resume_pc: u32,
        operation: &'static str,
    ) -> Step {
        self.await_host_mode(
            fut,
            deliver,
            resume_pc,
            operation,
            CancelMode::Complete,
            CallWait::default(),
        )
    }

    /// [`Isolate::await_host`] with what a deadline does to the call (`mode`) and how it waits
    /// (`wait`).
    fn await_host_mode<T: Into<Value> + 'static>(
        &mut self,
        mut fut: HostFuture<T>,
        deliver: Deliver,
        resume_pc: u32,
        operation: &'static str,
        mode: CancelMode,
        wait: CallWait,
    ) -> Step {
        let waker = self.task.cold.waker.clone();
        let mut cx = Context::from_waker(&waker);
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(r) => self.host_done(
                r.map(Into::into).map_err(PasError::from),
                deliver,
                resume_pc,
            ),
            // A callback from an extension cannot wait (`docs/spec/extensions.md` 5.2)
            Poll::Pending if self.ext_depth() > 0 => {
                Step::Error(rt(exc::INVALID_OPERATION, WAIT_IN_CALLBACK))
            }
            Poll::Pending => {
                self.set_pending(
                    HostCall::Future(Box::pin(Erased(fut))),
                    deliver,
                    resume_pc,
                    mode,
                    || operation.to_string(),
                    wait,
                );
                Step::Waiting
            }
        }
    }

    /// The running task keeps the call `call` while it waits for it, watched for the warning of
    /// a long operation unless that is off (`IsolateConfig::long_host_operation`, or
    /// `LogConfig::warnings`), the host has no clock, or the call waits for a peer or an event
    /// (`wait.unwatched`; `docs/spec/tasks.md` 5.5). An unwatched call adds no time to wake the
    /// isolate at.
    pub(super) fn set_pending(
        &mut self,
        call: HostCall,
        deliver: Deliver,
        resume_pc: u32,
        mode: CancelMode,
        operation: impl FnOnce() -> String,
        wait: CallWait,
    ) {
        let operation = operation();
        let watch = if wait.unwatched {
            None
        } else {
            self.watch_due().map(|due| Watch {
                operation: operation.clone(),
                target: wait.target,
                due,
            })
        };
        self.task.cold.host_wait = Some(Box::new(HostWait {
            mode,
            abandon: wait.abandon,
            operation,
            watch,
            isolate: None,
            spawned: wait.spawned,
            awaits: Vec::new(),
            waker: wait.waker,
        }));
        self.task.pending = Some(Pending {
            call,
            deliver,
            resume_pc,
        });
    }

    /// A host call is done: delivers its result and goes on at `resume_pc`.
    pub(super) fn host_done(
        &mut self,
        result: Result<Value, PasError>,
        deliver: Deliver,
        resume_pc: u32,
    ) -> Step {
        match self.deliver(result, deliver, resume_pc) {
            Ok(()) => Step::Continue,
            Err(e) => super::ext_log::poll_step(e),
        }
    }

    pub(super) fn deliver(
        &mut self,
        result: Result<Value, PasError>,
        deliver: Deliver,
        resume_pc: u32,
    ) -> Result<(), PollError> {
        let ext = match deliver {
            Deliver::Ext { index, .. } => Some(index as usize),
            _ => None,
        };
        let value = match result {
            Ok(v) => v,
            Err(e) => {
                return Err(match self.pas_error(e, ext) {
                    Ok(Ok(rt)) => PollError::Rt(rt),
                    Ok(Err(x)) => PollError::Throw(x),
                    Err(None) => PollError::Halt,
                    Err(Some(m)) => PollError::Fatal(super::heap::BadRef { message: m }),
                });
            }
        };
        match deliver {
            Deliver::Drop => {}
            Deliver::Reg(r) => {
                if let Some(v) = self.host_value_slot(value)? {
                    self.put(r as usize, v).map_err(PollError::Fatal)?;
                }
            }
            Deliver::Input => {
                let bytes = match value {
                    Value::Bytes(b) => b,
                    _ => Vec::new(),
                };
                self.input.receive(&bytes)?;
            }
            Deliver::Ext { reg, index } => {
                let module = std::sync::Arc::clone(&self.module);
                match self.deliver_ext(&module.exts[index as usize], value, reg) {
                    Ok(()) => {}
                    Err(super::ext::ValueFail::Rt(e)) => return Err(PollError::Rt(e)),
                    Err(super::ext::ValueFail::Fatal(m)) => {
                        return Err(PollError::Fatal(super::heap::BadRef { message: m }));
                    }
                }
                self.drain_ext_queue().map_err(PollError::Fatal)?;
            }
        }
        self.set_pc(resume_pc);
        Ok(())
    }

    /// The Pascal value of a host value, with a reference of its own (`None`: no value).
    fn host_value_slot(&mut self, v: Value) -> Result<Option<Slot>, PollError> {
        match v {
            Value::Str(text) => {
                // Strings from the host are UTF-8 (`docs/spec/bytecode.md` 2.6)
                if text.encode_utf16().count() > MAX_STRING_LEN {
                    return Err(rt(exc::OUT_OF_MEMORY, "out of memory").into());
                }
                let s = PStr::from_text(&text).map_err(|OutOfMemory| oom())?;
                Ok(Some(self.alloc_string(s)?))
            }
            _ => Ok(None),
        }
    }

    /// Polls the host call the task waits for, if any. `Ok(true)` when there is none (any more):
    /// the result has been delivered and the frame goes on at the call's `resume_pc`.
    pub(super) fn poll_pending(&mut self) -> Result<bool, PollError> {
        if self.task.pending.is_none() {
            return Ok(true);
        }
        let polled = self.poll_running_call();
        if let Some(message) = self.polled() {
            return Err(PollError::Fatal(super::heap::BadRef { message }));
        }
        let Poll::Ready(mut result) = polled else {
            // The records it wrote (`ext_log.rs`) come before the wait
            return if self.ext.log.is_empty() {
                Ok(false)
            } else {
                self.hold_pending().map_err(PollError::Fatal)
            };
        };
        let p = self.task.pending.take().expect("a call is pending");
        if !self.ext.log.is_empty() {
            match self.hold_result(result, p.deliver, p.resume_pc) {
                None => return Ok(true),
                Some(r) => result = r,
            }
        }
        self.deliver(result, p.deliver, p.resume_pc)?;
        Ok(true)
    }

    /// Polls the call the running task waits for, which it keeps.
    pub(super) fn poll_running_call(&mut self) -> Poll<Result<Value, PasError>> {
        let waker = self.waker_of_call();
        let mut cx = Context::from_waker(&waker);
        let p = self.task.pending.as_mut().expect("a call is pending");
        if let HostCall::Future(f) = &mut p.call {
            let r = f.as_mut().poll(&mut cx);
            self.start_asked();
            return r;
        }
        // A foreign call sees the isolate, so it is out of the task meanwhile
        let mut p = self.task.pending.take().expect("a call is pending");
        let r = self.poll_call(&mut p.call, &mut cx);
        self.task.pending = Some(p);
        r
    }

    pub(super) fn set_pc(&mut self, pc: u32) {
        if let Some(fr) = self.task.frames.last_mut() {
            fr.pc = pc;
        }
    }
}

/// The exception of a host error (`docs/spec/bytecode.md` chapter 4), for the VM's own
/// synchronous host calls: the mapping of [`puy_ext::host_exception`].
pub(super) fn host_rt_error(e: &puy_host::HostError) -> RtError {
    let Some((not_supported, code, kind)) = puy_ext::host_exception(e) else {
        return oom();
    };
    RtError {
        class: if not_supported {
            exc::NOT_SUPPORTED
        } else {
            exc::IN_OUT_ERROR
        },
        message: e.message.clone(),
        extra: Extra::Host { code, kind },
    }
}

#[cfg(test)]
mod tests {
    use puy_ext::Value;

    // The bytes of `Console::read` stay bytes as values, the empty result of the end of input
    // too (`Deliver::Input` reads only `Value::Bytes`).
    #[test]
    fn read_results_as_values() {
        assert!(matches!(Value::from(b"a\n".to_vec()), Value::Bytes(b) if b == b"a\n"));
        assert!(matches!(Value::from(Vec::<u8>::new()), Value::Bytes(b) if b.is_empty()));
    }
}
