//! The wakers of Rust on both sides of the ABI: a [`Waker`] shown as a [`PuyWaker`], and the other
//! way round. A waker that comes back to the side that made it is the one it was, so that the
//! runtime knows the waker of its own task again (`docs/spec/c-abi.md` 8.5).

extern crate alloc;

use alloc::boxed::Box;
use core::ffi::c_void;
use core::mem::ManuallyDrop;
use core::task::{RawWaker, RawWakerVTable, Waker};

use crate::{PuyWaker, PuyWakerFunctions};

/// `waker` for the other side, valid as long as `waker` is.
pub fn lend(waker: &Waker) -> PuyWaker {
    if core::ptr::eq(waker.vtable(), &LENT) || core::ptr::eq(waker.vtable(), &COPIED) {
        // It is the other side's
        // SAFETY: the data of these two tables is a `PuyWaker`, there while `waker` is
        return unsafe { *waker.data().cast::<PuyWaker>() };
    }
    PuyWaker {
        data: core::ptr::from_ref(waker).cast_mut().cast(),
        functions: &FUNCTIONS,
    }
}

/// Runs `f` with the waker the other side lent.
///
/// # Safety
///
/// `waker` is one the ABI allows, valid until this returns.
pub unsafe fn with_lent<R>(waker: *const PuyWaker, f: impl FnOnce(&Waker) -> R) -> R {
    // SAFETY: the caller's promise; the data of `FUNCTIONS` is a `Waker` of this side
    unsafe {
        if core::ptr::eq((*waker).functions, &FUNCTIONS) {
            return f(&*(*waker).data.cast::<Waker>());
        }
        // It owns nothing
        let waker = ManuallyDrop::new(Waker::from_raw(RawWaker::new(waker.cast(), &LENT)));
        f(&waker)
    }
}

// ---- Those of this side ----

/// The functions of the wakers of this side. The data is a `Waker`: the caller's for one that is
/// lent, one in a box of its own for a copy.
static FUNCTIONS: PuyWakerFunctions = PuyWakerFunctions {
    size: size_of::<PuyWakerFunctions>() as u32,
    reserved: 0,
    clone: Some(own_clone),
    wake: Some(own_wake),
    drop: Some(own_drop),
};

unsafe extern "C" fn own_clone(data: *mut c_void) -> *mut c_void {
    // SAFETY: the data of a waker of this side, valid by the ABI
    let waker = unsafe { &*data.cast::<Waker>() };
    Box::into_raw(Box::new(waker.clone())).cast()
}

unsafe extern "C" fn own_wake(data: *mut c_void) {
    // SAFETY: as in `own_clone`
    unsafe { &*data.cast::<Waker>() }.wake_by_ref();
}

unsafe extern "C" fn own_drop(data: *mut c_void) {
    // SAFETY: a copy `own_clone` made, dropped once
    drop(unsafe { Box::from_raw(data.cast::<Waker>()) });
}

// ---- Those of the other side ----

/// A waker lent by the other side: the data is the [`PuyWaker`] itself.
static LENT: RawWakerVTable =
    RawWakerVTable::new(other_clone, other_wake_by_ref, other_wake_by_ref, |_| {});
/// A copy, in a box of its own.
static COPIED: RawWakerVTable = RawWakerVTable::new(
    other_clone,
    |data| {
        // SAFETY: the functions below, in the place of the one that takes the waker
        unsafe {
            other_wake_by_ref(data);
            other_drop(data);
        }
    },
    other_wake_by_ref,
    other_drop,
);

/// The waker behind the data of one of the two.
///
/// # Safety
///
/// It is that.
unsafe fn other_of<'a>(data: *const ()) -> (&'a PuyWaker, &'a PuyWakerFunctions) {
    // SAFETY: the caller's promise; the functions stay until the process ends
    unsafe {
        let waker = &*data.cast::<PuyWaker>();
        (waker, &*waker.functions)
    }
}

const NO_NULL: &str = "the functions of a waker are never NULL";

unsafe fn other_clone(data: *const ()) -> RawWaker {
    // SAFETY: called by a `Waker` made here, from any thread, as the ABI allows
    unsafe {
        let (waker, functions) = other_of(data);
        let copy = Box::new(PuyWaker {
            data: functions.clone.expect(NO_NULL)(waker.data),
            functions: waker.functions,
        });
        RawWaker::new(Box::into_raw(copy).cast_const().cast(), &COPIED)
    }
}

unsafe fn other_wake_by_ref(data: *const ()) {
    // SAFETY: as in `other_clone`
    unsafe {
        let (waker, functions) = other_of(data);
        functions.wake.expect(NO_NULL)(waker.data);
    }
}

unsafe fn other_drop(data: *const ()) {
    // SAFETY: a copy `other_clone` made, dropped once
    unsafe {
        let copy = Box::from_raw(data.cast_mut().cast::<PuyWaker>());
        (*copy.functions).drop.expect(NO_NULL)(copy.data);
    }
}
