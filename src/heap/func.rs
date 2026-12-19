//! Functions: a Lua closure is a loaded prototype plus its upvalues, held inline after the header;
//! a native is a Rust function. Upvalues are Lua's: open while the variable's register is live
//! (pointing into the VM stack), closed (holding the value) after.

use crate::image::imports;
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
    /// The native's import index plus one; 0 for none (an image holds no bootstrap address).
    pub native: usize,
}

impl Func {
    /// The header with room for `nup` upvalues (the caller places them).
    pub fn header(fun: *const Fun, native: Option<NativeFn>, nup: usize) -> Func {
        Func { marked: false, nup: nup as u32, fun, native: native.map_or(0, |f| imports::index_of(f) + 1) }
    }
    /// The native function this function runs, if it is one.
    #[inline(always)]
    pub fn native(&self) -> Option<NativeFn> {
        (self.native != 0).then(|| imports::native(self.native - 1))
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
    /// Sets upvalue `n` to `u`.
    #[inline(always)]
    pub fn set_upval(&mut self, n: usize, u: *mut UpVal) {
        self.upvals_mut()[n] = u;
    }
    #[inline(always)]
    pub(super) fn upvals_mut(&mut self) -> &mut [*mut UpVal] {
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
    pub(super) v: *mut Value,
    pub(super) closed: Value,
}

/// Byte offsets of the upvalue fields the generated handlers read (`qc/ops/prims.qc`).
pub mod layout {
    use super::UpVal;
    pub const V: usize = std::mem::offset_of!(UpVal, v);
}

impl UpVal {
    /// The variable's address: a stack slot while open (it is then read only).
    #[inline(always)]
    pub fn var(&self) -> *const Value {
        self.v
    }
    /// The variable's value.
    #[inline(always)]
    pub fn get(&self) -> Value {
        // SAFETY: the variable is live: a stack slot of an open upvalue, or `closed`.
        unsafe { *self.v }
    }
    /// Stores the variable.
    #[inline(always)]
    pub fn set(&mut self, x: Value) {
        // SAFETY: as `get`, uniquely borrowed.
        unsafe { *self.v = x }
    }
    /// Closes the upvalue: it holds the variable's value from now on.
    pub fn close(&mut self) {
        self.closed = self.get();
        self.v = &raw mut self.closed;
    }
}

/// An integer outside the unboxed range (`TAG_BIGINT`), interned so equal integers are one object.
#[repr(C)]
pub struct BigInt {
    pub marked: bool,
    pub v: i64,
}
