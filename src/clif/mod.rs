pub mod code;
pub mod image;
pub mod print;
#[cfg(target_arch = "x86_64")]
pub mod ir;
#[cfg(target_arch = "x86_64")]
pub mod x64;
#[cfg(not(target_arch = "x86_64"))]
mod cranelift;

#[cfg(not(target_arch = "x86_64"))]
use cranelift::compile;
#[cfg(target_arch = "x86_64")]
use x64::compile;

pub type R<T> = Result<T, String>;

/// The code of one function: relocations as place, whether it is an 8-byte address, name and addend; and the form that made each run of code, from 1.
pub struct Code { pub bytes: Vec<u8>, pub relocs: Vec<(u32, bool, u32, i64)>, pub runs: Vec<(u32, u32)> }
