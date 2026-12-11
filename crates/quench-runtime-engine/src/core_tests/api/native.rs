//! The runtime's `api::native`, whose items `api` re-exports, so the moved tests' `super::` paths read them.
#[allow(unused_imports)]
pub(crate) use super::*;
mod tests;
