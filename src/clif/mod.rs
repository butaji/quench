#[cfg(feature = "printer")]
pub mod code;
pub mod image;
pub mod pages;
#[cfg(feature = "printer")]
pub mod print;

pub type R<T> = Result<T, String>;
