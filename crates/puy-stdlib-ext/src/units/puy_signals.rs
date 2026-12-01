//! The host boundary for `Puy.Signals`. The watcher's queue lives in the host; the waits and
//! the select case are Pascal.

#[puy_ext::pascal_module(unit = "Puy.Signals.Native")]
pub mod native {
    use std::future::Future;

    use puy_ext::prelude::*;
    use puy_ext::{HostErrorKind, Signal, SignalWatch, SilentSignalWatch};

    // The ordinals of Puy.Signals.TSignal of the watchable signals, in the order of
    // `Signal::ALL`. Keep in sync with the order of TSignal and with Watchable in
    // Puy.Signals.pas, which checks the set before it comes here.
    const ORDINALS: [i32; Signal::ALL.len()] = [0, 1, 2, 9, 11, 14, 15, 21];

    fn ordinal(signal: Signal) -> i32 {
        ORDINALS[signal.index()]
    }

    #[pascal_class(name = "TNativeSignalWatch")]
    pub struct NativeSignalWatch {
        watch: Box<dyn SignalWatch>,
    }

    #[pascal_methods]
    impl NativeSignalWatch {
        /// Completes once a signal is queued, leaving it there.
        #[pascal_function(cancel = "drop", watch = false)]
        pub fn wait_ready(&mut self) -> impl Future<Output = Result<(), PasError>> + 'static {
            let ready = self.watch.ready();
            async move {
                ready.await.map_err(|error| {
                    if error.kind == HostErrorKind::InvalidOperation {
                        PasError::new("EInvalidOperation", error.message)
                    } else {
                        PasError::host(&error, format!("cannot wait for a signal: {}", error.fixed_text()))
                    }
                })
            }
        }

        /// The ordinal of the oldest queued signal, left queued; -1 if none.
        pub fn peek(&self) -> i32 {
            self.watch.peek().map_or(-1, ordinal)
        }

        /// Takes the oldest queued signal: its ordinal, or -1 if none.
        pub fn try_next(&mut self) -> i32 {
            self.watch.try_next().map_or(-1, ordinal)
        }

        pub fn close(&mut self) {
            self.watch.close();
        }
    }

    /// Starts watching the signals of the given ordinals, which the caller checked.
    #[pascal_function]
    pub fn watch_signals(ctx: &mut CallCtx<'_>, ordinals: Vec<i32>) -> Result<NativeSignalWatch, PasError> {
        let signals = ordinals.iter().map(|&value| {
            ORDINALS.iter().position(|&known| known == value)
                .map(|index| Signal::ALL[index])
                .ok_or_else(|| PasError::argument(format!("TSignals.Watch: invalid signal {value}")))
        }).collect::<Result<Vec<_>, _>>()?;
        let watch = match ctx.host().process.as_deref_mut() {
            Some(process) => process.watch_signals(&signals).map_err(|error| {
                PasError::host(&error, format!("cannot watch signals: {}", error.fixed_text()))
            })?,
            None => Box::new(SilentSignalWatch::default()),
        };
        Ok(NativeSignalWatch { watch })
    }

    /// `TSignals.ShutdownGrace` in milliseconds; past `High(Integer)` (no limit), `High(Integer)`.
    #[pascal_function]
    pub fn get_shutdown_grace(ctx: &mut CallCtx<'_>) -> i32 {
        i32::try_from(ctx.shutdown_grace().as_millis()).unwrap_or(i32::MAX)
    }

    /// Sets `TSignals.ShutdownGrace`: milliseconds the caller checked (0 or more, in the root).
    #[pascal_function]
    pub fn set_shutdown_grace(ctx: &mut CallCtx<'_>, millis: i32) -> Result<(), PasError> {
        let millis = u64::try_from(millis)
            .map_err(|_| PasError::range_error(format!("invalid grace period {millis}")))?;
        ctx.set_shutdown_grace(std::time::Duration::from_millis(millis));
        Ok(())
    }
}
