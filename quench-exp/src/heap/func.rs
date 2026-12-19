//! Functions: a Lua closure is a loaded prototype plus its upvalues, held inline after the header;
//! a native is a Rust function. Upvalues are Lua's: open while the variable's register is live
//! (pointing into the VM stack), closed (holding the value) after.

use crate::value::Value;
use crate::vm::NativeFn;
use crate::vm::fun::Fun;

#[repr(C)]
pub struct Func {
    pub marked: bool,
    /// Upvalues inline after the header.
    nup: u32,
    /// The prototype; null for a native.
    pub fun: *const Fun,
    pub native: Option<NativeFn>,
}

impl Func {
    /// The header with room for `nup` upvalues (the caller places them).
    pub fn header(fun: *const Fun, native: Option<NativeFn>, nup: usize) -> Func {
        Func { marked: false, nup: nup as u32, fun, native }
    }
    /// Bytes of a function with `nup` upvalues.
    pub fn size(nup: usize) -> usize {
        size_of::<Func>() + nup * size_of::<*mut UpVal>()
    }
    pub fn nup(&self) -> usize {
        self.nup as usize
    }
    #[inline(always)]
    pub fn upvals(&self) -> &[*mut UpVal] {
        // SAFETY: a function holds `nup` upvalue pointers after its header.
        unsafe { std::slice::from_raw_parts((self as *const Func).add(1).cast(), self.nup()) }
    }
    #[inline(always)]
    pub fn upvals_mut(&mut self) -> &mut [*mut UpVal] {
        // SAFETY: as `upvals`, uniquely borrowed.
        unsafe { std::slice::from_raw_parts_mut((self as *mut Func).add(1).cast(), self.nup()) }
    }
    /// Upvalue `n`, unchecked.
    ///
    /// # Safety
    /// `n` is below the upvalue count.
    #[inline(always)]
    pub unsafe fn upval(&self, n: usize) -> *mut UpVal {
        // SAFETY: as the contract.
        unsafe { *(self as *const Func).add(1).cast::<*mut UpVal>().add(n) }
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
