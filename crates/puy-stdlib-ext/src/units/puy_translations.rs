//! Reads OS language preferences for the Pascal unit `Puy.Translations`.

#[puy_ext::pascal_module(unit = "Puy.Translations.Native")]
pub mod native {
    use puy_ext::prelude::*;

    /// Language tags in OS preference order, or an empty array if unavailable.
    #[pascal_function]
    pub fn preferred_languages(ctx: &mut CallCtx<'_>) -> Vec<String> {
        ctx.host()
            .os
            .as_deref_mut()
            .and_then(|os| os.preferred_languages().ok())
            .unwrap_or_default()
    }
}
