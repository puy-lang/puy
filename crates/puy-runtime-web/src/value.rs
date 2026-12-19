//! A value of JavaScript the runtime holds (`docs/design/wasm.md` 4.1, `docs/spec/web.md` 3.3):
//! the value stays in the glue's table of values, and the runtime keeps its number. Dropping the
//! handle tells the glue (`puy_release`), which forgets the value.

/// The number of a value of the glue's table, released when dropped.
#[derive(Debug, PartialEq, Eq)]
pub struct JsValue(u32);

impl JsValue {
    /// Takes ownership of the number `handle` the glue gave (an import that put a value in its
    /// table, or the bytes of a completion).
    pub fn from_handle(handle: u32) -> JsValue {
        JsValue(handle)
    }

    /// The number, to pass to an import that uses the value.
    pub fn handle(&self) -> u32 {
        self.0
    }
}

impl Drop for JsValue {
    fn drop(&mut self) {
        release(self.0);
    }
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
fn release(handle: u32) {
    // SAFETY: an import without pointers
    unsafe { crate::imports::puy_release(handle) }
}

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
thread_local! {
    // Outside the browser (the unit tests), the numbers released
    pub(crate) static RELEASED: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
fn release(handle: u32) {
    RELEASED.with_borrow_mut(|r| r.push(handle));
}

#[cfg(test)]
mod tests {
    use super::*;

    // The glue is told once, when the handle is dropped.
    #[test]
    fn drop_releases_the_value() {
        let v = JsValue::from_handle(7);
        assert_eq!(v.handle(), 7);
        assert!(RELEASED.with_borrow(Vec::is_empty));
        drop(v);
        assert_eq!(RELEASED.with_borrow(Vec::clone), [7]);
    }
}
