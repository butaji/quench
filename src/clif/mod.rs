
pub mod code;
pub mod image;
#[cfg(feature = "compiler")]
pub mod print;
#[cfg(feature = "compiler")]
mod unit;

pub type R<T> = Result<T, String>;
