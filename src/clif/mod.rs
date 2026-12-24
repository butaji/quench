#[cfg(feature = "printer")]
pub mod code;
pub mod image;
pub mod pages;
#[cfg(feature = "printer")]
pub mod print;

#[cfg_attr(not(all(feature = "printer", target_os = "linux", target_arch = "x86_64")), path = "uses_none.rs")]
pub mod uses;

pub type R<T> = Result<T, String>;
