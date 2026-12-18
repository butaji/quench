//! Functions: a Lua closure is a loaded prototype plus its upvalues; a native is a Rust function.
//! Upvalues are Lua's: open while the variable's register is live (pointing into the VM stack),
//! closed (holding the value) after.

use crate::value::Value;
use crate::vm::NativeFn;
use crate::vm::fun::Fun;

#[repr(C)]
pub struct Func {
    pub marked: bool,
    /// The prototype; null for a native.
    pub fun: *const Fun,
    pub native: Option<NativeFn>,
    pub upvals: Box<[*mut UpVal]>,
}

impl Func {
    pub fn bytes(&self) -> usize {
        size_of::<Func>() + self.upvals.len() * size_of::<*mut UpVal>()
    }
}

#[repr(C)]
pub struct UpVal {
    pub marked: bool,
    /// The variable: a stack slot while open, `closed` after.
    pub v: *mut Value,
    pub closed: Value,
}

/// An integer outside the unboxed range (`TAG_BIGINT`), interned so equal integers are one object.
#[repr(C)]
pub struct BigInt {
    pub marked: bool,
    pub v: i64,
}
