//! The product name this build shows. build.rs takes it from the pack through
//! `HOVER_BRAND`; a build without one is Hover. Identifiers do not change.

/// The name as a literal, for `concat!`.
macro_rules! brand {
    () => {
        env!("BRAND")
    };
}
pub(crate) use brand;

pub const NAME: &str = brand!();
