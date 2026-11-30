//! The host notification function used by `Puy.Service`.

#[puy_ext::pascal_module(unit = "Puy.Service.Native")]
pub mod native {
    use puy_ext::prelude::*;

    #[pascal_function]
    pub fn notify(ctx: &mut CallCtx<'_>, socket: &str, state: &str) -> bool {
        ctx.host()
            .process
            .as_deref_mut()
            .is_some_and(|process| process.notify_service(socket, state).unwrap_or(false))
    }
}
