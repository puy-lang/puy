//! Waiting for a `Promise` of the glue (`docs/design/wasm.md` 4.2, `docs/spec/web.md` 3.2).
//!
//! A suspendable host call starts the operation in JavaScript through an import, with the number
//! of the operation [`begin`] gave it, and returns an [`Operation`]: a `Future` that is `Pending`
//! until the glue calls the export `puy_complete` with the number, the status and the bytes of
//! the result. The `Waker` it keeps is then woken, which calls the isolate's notifier
//! (`puy_schedule`). Dropping an operation before it completes (a deadline, a canceled task)
//! tells the glue with `puy_cancel`, which stops what it can and drops the result.
//!
//! A completion that carries a value of the glue's table (the number of a body, of a
//! `WebSocket`) must not be lost when the operation is dropped after the glue completed it but
//! before it was polled again: the section waits for it through [`Settled`], which hands such a
//! completion to the section to release or keep (`docs/spec/web.md` 3.3).

use std::cell::RefCell;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll, Waker};

/// The result of an operation: the status the glue gave (0 for success; the meaning of the others
/// is the operation's) and the bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Completion {
    pub status: i32,
    pub bytes: Vec<u8>,
}

#[derive(Default)]
struct Slot {
    result: Option<Completion>,
    waker: Option<Waker>,
}

#[derive(Default)]
struct Table {
    next: u32,
    slots: HashMap<u32, Slot>,
}

thread_local! {
    // The browser has one thread: the operations of every isolate of the page
    static TABLE: RefCell<Table> = RefCell::default();
}

/// A new operation: its number, which the caller passes to the import that starts it.
pub fn begin() -> Operation {
    TABLE.with_borrow_mut(|t| {
        // Skip the numbers still in use when the counter wraps
        loop {
            t.next = t.next.wrapping_add(1);
            if t.next != 0 && !t.slots.contains_key(&t.next) {
                break;
            }
        }
        let id = t.next;
        t.slots.insert(id, Slot::default());
        Operation { id, done: false }
    })
}

/// The glue completed the operation `id` (the export `puy_complete`): keeps the result and wakes
/// the task that waits. A number nobody waits for any more (dropped) is ignored.
pub fn complete(id: u32, result: Completion) {
    let waker = TABLE.with_borrow_mut(|t| {
        let slot = t.slots.get_mut(&id)?;
        slot.result = Some(result);
        slot.waker.take()
    });
    if let Some(w) = waker {
        w.wake();
    }
}

/// An operation of the glue being waited for.
pub struct Operation {
    id: u32,
    done: bool,
}

impl Operation {
    /// The number the glue knows the operation by.
    pub fn id(&self) -> u32 {
        self.id
    }

    /// Whether the glue has completed the operation with `status`, without taking the completion.
    pub fn is_done(&self, status: i32) -> bool {
        TABLE.with_borrow(|t| {
            let result = t.slots.get(&self.id).and_then(|slot| slot.result.as_ref());
            result.is_some_and(|done| done.status == status)
        })
    }
}

impl Future for Operation {
    type Output = Completion;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Completion> {
        let id = self.id;
        let ready = TABLE.with_borrow_mut(|t| {
            let slot = t
                .slots
                .get_mut(&id)
                .expect("an operation keeps its slot until it ends");
            match slot.result.take() {
                Some(r) => {
                    t.slots.remove(&id);
                    Some(r)
                }
                None => {
                    slot.waker = Some(cx.waker().clone());
                    None
                }
            }
        });
        match ready {
            Some(r) => {
                self.done = true;
                Poll::Ready(r)
            }
            None => Poll::Pending,
        }
    }
}

impl Drop for Operation {
    fn drop(&mut self) {
        if self.done {
            return;
        }
        let completed = TABLE
            .with_borrow_mut(|t| t.slots.remove(&self.id))
            .is_some_and(|slot| slot.result.is_some());
        if !completed {
            cancel(self.id);
        }
    }
}

/// An operation of the glue that, dropped after the glue completed it but before it was polled
/// again, hands the completion to `dropped` instead of losing it.
pub struct Settled<F: FnOnce(Completion)> {
    op: Option<Operation>,
    dropped: Option<F>,
}

impl<F: FnOnce(Completion)> Settled<F> {
    pub fn new(op: Operation, dropped: F) -> Settled<F> {
        Settled {
            op: Some(op),
            dropped: Some(dropped),
        }
    }
}

impl<F: FnOnce(Completion) + Unpin> Future for Settled<F> {
    type Output = Completion;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Completion> {
        let op = self.op.as_mut().expect("polled after it was ready");
        let done = std::task::ready!(Pin::new(op).poll(cx));
        self.op = None;
        Poll::Ready(done)
    }
}

impl<F: FnOnce(Completion)> Drop for Settled<F> {
    fn drop(&mut self) {
        let (Some(mut op), Some(dropped)) = (self.op.take(), self.dropped.take()) else {
            return;
        };
        // Once: a pending operation stays pending, and dropping it cancels it
        if let Poll::Ready(done) = Pin::new(&mut op).poll(&mut Context::from_waker(Waker::noop())) {
            dropped(done);
        }
    }
}

/// Tells the glue that `id` is no longer waited for.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
fn cancel(id: u32) {
    // SAFETY: an import without pointers
    unsafe { crate::imports::puy_cancel(id) }
}

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
thread_local! {
    // Outside the browser (the unit tests), the operations canceled
    static CANCELED: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
}

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
fn cancel(id: u32) {
    CANCELED.with_borrow_mut(|c| c.push(id));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::Wake;

    struct Count(AtomicUsize);

    impl Wake for Count {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    // An operation is pending until the glue completes it, which wakes the waiting task once;
    // the next poll gives the status and the bytes.
    #[test]
    fn completion_wakes_and_resolves() {
        let count = Arc::new(Count(AtomicUsize::new(0)));
        let waker = Waker::from(count.clone());
        let mut cx = Context::from_waker(&waker);
        let mut op = Box::pin(begin());
        assert_eq!(op.as_mut().poll(&mut cx), Poll::Pending);
        complete(
            op.id(),
            Completion {
                status: 0,
                bytes: b"ok".to_vec(),
            },
        );
        assert_eq!(count.0.load(Ordering::Relaxed), 1);
        assert_eq!(
            op.as_mut().poll(&mut cx),
            Poll::Ready(Completion {
                status: 0,
                bytes: b"ok".to_vec()
            })
        );
        drop(op);
        assert_eq!(CANCELED.with_borrow(Vec::clone), Vec::<u32>::new());
    }

    // Dropping an operation before it completes tells the glue (`puy_cancel`), and a completion
    // that comes after is dropped.
    #[test]
    fn dropped_operation_is_canceled() {
        let op = begin();
        let id = op.id();
        drop(op);
        assert_eq!(CANCELED.with_borrow(Vec::clone), [id]);
        complete(
            id,
            Completion {
                status: 0,
                bytes: Vec::new(),
            },
        );
        assert!(TABLE.with_borrow(|t| t.slots.is_empty()));
    }

    // An operation completed but not polled again is not canceled when dropped: the glue is
    // done with it.
    #[test]
    fn completed_operation_is_not_canceled() {
        let op = begin();
        complete(
            op.id(),
            Completion {
                status: 3,
                bytes: Vec::new(),
            },
        );
        drop(op);
        assert_eq!(CANCELED.with_borrow(Vec::clone), Vec::<u32>::new());
        assert!(TABLE.with_borrow(|t| t.slots.is_empty()));
    }

    // A settled operation dropped after the glue completed it hands the completion on, once,
    // instead of losing it; the glue is not told to cancel it.
    #[test]
    fn completed_operation_is_handed_on() {
        let handed = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&handed);
        let op = begin();
        let id = op.id();
        let settled = Settled::new(op, move |done| sink.borrow_mut().push(done));
        complete(
            id,
            Completion {
                status: 2,
                bytes: b"late".to_vec(),
            },
        );
        drop(settled);
        assert_eq!(
            *handed.borrow(),
            [Completion {
                status: 2,
                bytes: b"late".to_vec()
            }]
        );
        assert_eq!(CANCELED.with_borrow(Vec::clone), Vec::<u32>::new());
    }

    // A pending operation dropped is not handed on (the glue is told to stop it instead).
    #[test]
    fn pending_operation_is_not_handed_on() {
        let handed = Rc::new(RefCell::new(false));
        let flag = Rc::clone(&handed);
        let op = begin();
        let id = op.id();
        drop(Settled::new(op, move |_| *flag.borrow_mut() = true));
        assert!(!*handed.borrow());
        assert_eq!(CANCELED.with_borrow(Vec::clone), [id]);
    }

    // A settled operation polled to the end gives the completion and does not hand it on when
    // dropped after.
    #[test]
    fn polled_completion_is_not_handed_on() {
        let handed = Rc::new(RefCell::new(false));
        let flag = Rc::clone(&handed);
        let op = begin();
        let id = op.id();
        let mut settled = Settled::new(op, move |_| *flag.borrow_mut() = true);
        complete(
            id,
            Completion {
                status: 0,
                bytes: Vec::new(),
            },
        );
        let mut cx = Context::from_waker(Waker::noop());
        assert!(matches!(
            Pin::new(&mut settled).poll(&mut cx),
            Poll::Ready(Completion { status: 0, .. })
        ));
        drop(settled);
        assert!(!*handed.borrow());
    }
}
