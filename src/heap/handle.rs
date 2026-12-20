//! Branded GC lifetimes and typed heap handles (zero runtime overhead, `#[repr(transparent)]`).
//!
//! - `NoGc<'gc>` is an invariant lifetime token proving no GC runs while `'gc` is alive. Because
//!   it borrows `&Vm` immutably, Rust forbids holding any `Gc<'gc, T>` across an allocating or
//!   collecting `&mut Vm` call — turning missing-root bugs into compile-time errors.
//! - `Gc<'gc, T>` is a typed, tag-verified handle; dereferencing it requires the matching `NoGc<'gc>`
//!   and never exposes raw `Value::as_ptr` tag-confusion UB.
//! - `TypedValue<'gc>` decodes a `Value` word once into its exact variant.
//! - `Rooted<'r, T>` is a typed handle backed by a `Roots` scope lifetime `'r` that survives GC
//!   safe points and cannot escape `vm.rooted(...)`.

use std::marker::PhantomData;

use super::func::{BigInt, Func};
use super::str::Str;
use super::table::Table;
use crate::value::{TAG_BIGINT, TAG_BLOCK, TAG_CONST, TAG_FUNC, TAG_INT, TAG_MIN, TAG_STR, TAG_TABLE, Value};
use crate::vm::Vm;

/// Invariant lifetime token proving no GC collection runs for `'gc`.
#[derive(Clone, Copy)]
pub struct NoGc<'gc>(PhantomData<*mut &'gc ()>);

impl Vm {
    /// Borrows a no-GC proof token tied to `&self`: no `&mut self` (alloc/collect) may occur
    /// while any `Gc<'gc, T>` or `TypedValue<'gc>` derived from this token is still live.
    #[inline(always)]
    pub fn no_gc(&self) -> NoGc<'_> {
        NoGc(PhantomData)
    }
}

/// A heap object type carrying its NaN-box tag.
pub trait HeapObj: Sized {
    const TAG: u64;
}

impl HeapObj for Str {
    const TAG: u64 = TAG_STR;
}
impl HeapObj for Table {
    const TAG: u64 = TAG_TABLE;
}
impl HeapObj for Func {
    const TAG: u64 = TAG_FUNC;
}
impl HeapObj for BigInt {
    const TAG: u64 = TAG_BIGINT;
}

/// A tag-verified heap pointer valid only while `NoGc<'gc>` proves no collection occurs.
#[repr(transparent)]
pub struct Gc<'gc, T: HeapObj> {
    ptr: *mut T,
    _gc: PhantomData<&'gc ()>,
}

impl<'gc, T: HeapObj> Clone for Gc<'gc, T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<'gc, T: HeapObj> Copy for Gc<'gc, T> {}

impl<'gc, T: HeapObj> Gc<'gc, T> {
    /// Creates a typed handle from a raw value.
    ///
    /// # Safety
    /// If `v` has `T::TAG`, it must be a live `T` owned by the VM that issued `gc` and remain
    /// live while the returned handle is used.
    #[inline(always)]
    pub unsafe fn from_value(v: Value, _gc: NoGc<'gc>) -> Option<Self> {
        if v.is(T::TAG) {
            Some(Gc { ptr: v.as_ptr::<T>(), _gc: PhantomData })
        } else {
            None
        }
    }
    #[inline(always)]
    /// Dereferences this handle.
    ///
    /// # Safety
    /// `gc` must have been issued by the VM that owns this live object. No collection may have
    /// reclaimed the object since this handle was created.
    pub unsafe fn as_ref(self, _gc: NoGc<'gc>) -> &'gc T {
        // SAFETY: tag verified at construction and `NoGc<'gc>` prevents collection during `'gc`.
        unsafe { &*self.ptr }
    }
}

impl<'gc> Gc<'gc, Str> {
    #[inline(always)]
    /// Reads the bytes of this live string.
    ///
    /// # Safety
    /// `gc` must have been issued by the VM that owns this string. No collection may have
    /// reclaimed the string since this handle was created.
    pub unsafe fn bytes(self, _gc: NoGc<'gc>) -> &'gc [u8] {
        // SAFETY: tag verified at construction and `NoGc<'gc>` prevents collection during `'gc`.
        unsafe { Str::bytes(self.ptr) }
    }
}

/// A single-decode typed view of a NaN-boxed `Value`, valid for `'gc`.
pub enum TypedValue<'gc> {
    Nil,
    Bool(bool),
    Int(i64),
    Float(f64),
    Block(u32),
    Str(Gc<'gc, Str>),
    Table(Gc<'gc, Table>),
    Func(Gc<'gc, Func>),
    BigInt(Gc<'gc, BigInt>),
}

impl Value {
    /// Decodes `self` once under `gc`, producing typed handles whose lifetimes cannot cross GC.
    ///
    /// # Safety
    /// Every heap pointer in `self` must point to a live object of the tag's type, owned by the VM
    /// that issued `gc`.
    #[inline(always)]
    pub(crate) unsafe fn typed<'gc>(self, _gc: NoGc<'gc>) -> TypedValue<'gc> {
        match self.tag() {
            t if t < TAG_MIN => TypedValue::Float(self.as_float()),
            TAG_INT => TypedValue::Int(self.as_int()),
            TAG_CONST => match self.payload() {
                0 => TypedValue::Nil,
                1 => TypedValue::Bool(false),
                _ => TypedValue::Bool(true),
            },
            TAG_BLOCK => TypedValue::Block(self.payload() as u32),
            TAG_STR => TypedValue::Str(Gc { ptr: self.as_ptr::<Str>(), _gc: PhantomData }),
            TAG_TABLE => TypedValue::Table(Gc { ptr: self.as_ptr::<Table>(), _gc: PhantomData }),
            TAG_FUNC => TypedValue::Func(Gc { ptr: self.as_ptr::<Func>(), _gc: PhantomData }),
            TAG_BIGINT => TypedValue::BigInt(Gc { ptr: self.as_ptr::<BigInt>(), _gc: PhantomData }),
            _ => unreachable!("invalid NaN-box tag"),
        }
    }
}

/// A typed handle rooted in a `vm.rooted(...)` scope for lifetime `'r`: safe across GC cycles.
#[repr(transparent)]
pub struct Rooted<'r, T: HeapObj> {
    ptr: *mut T,
    _root: PhantomData<&'r ()>,
}

impl<'r, T: HeapObj> Clone for Rooted<'r, T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<'r, T: HeapObj> Copy for Rooted<'r, T> {}

impl<'r, T: HeapObj> Rooted<'r, T> {
    /// Roots a tag-checked `Value` in `roots` for `'r`.
    ///
    /// # Safety
    /// If `v` has `T::TAG`, it must be a live `T` owned by `vm`. `roots` must belong to that same
    /// VM and remain active for the returned handle's lifetime.
    #[inline(always)]
    pub unsafe fn from_value(roots: &'r mut crate::vm::Roots, vm: &mut Vm, v: Value) -> Option<Self> {
        if v.is(T::TAG) {
            // SAFETY: this function's contract requires `v` to belong to `vm`, and Roots checks
            // that `vm` owns the active scope.
            roots.push(vm, v);
            Some(Rooted { ptr: v.as_ptr::<T>(), _root: PhantomData })
        } else {
            None
        }
    }
    #[inline(always)]
    /// Borrows this rooted object without a collection guard.
    ///
    /// # Safety
    /// `gc` must have been issued by the VM that owns this object.
    pub unsafe fn as_gc<'gc>(self, _gc: NoGc<'gc>) -> Gc<'gc, T> {
        Gc { ptr: self.ptr, _gc: PhantomData }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::Vm;

    #[test]
    fn typed_value_decodes_all_variants() {
        let mut vm = Vm::new();
        let s = vm.string(b"hello");
        let t = vm.table();
        let gc = vm.no_gc();
        // SAFETY: all immediates are valid and the heap values were allocated by `vm` above.
        assert!(matches!(unsafe { Value::NIL.typed(gc) }, TypedValue::Nil));
        assert!(matches!(unsafe { Value::TRUE.typed(gc) }, TypedValue::Bool(true)));
        assert!(matches!(unsafe { Value::FALSE.typed(gc) }, TypedValue::Bool(false)));
        assert!(matches!(unsafe { Value::int(42).typed(gc) }, TypedValue::Int(42)));
        assert!(matches!(unsafe { Value::float(2.5).typed(gc) }, TypedValue::Float(2.5)));
        assert!(matches!(unsafe { Value::block(7).typed(gc) }, TypedValue::Block(7)));
        match unsafe { s.typed(gc) } {
            TypedValue::Str(h) => {
                // SAFETY: `s` is a live string allocated by `vm`.
                assert_eq!(unsafe { h.bytes(gc) }, b"hello")
            }
            _ => panic!("expected Str"),
        }
        assert!(matches!(unsafe { t.typed(gc) }, TypedValue::Table(_)));
        // SAFETY: `s` is a live string owned by `vm`.
        assert!(unsafe { Gc::<Table>::from_value(s, gc) }.is_none());
    }

    #[test]
    fn rooted_handle_survives_collect() {
        let mut vm = Vm::new();
        let raw = vm.string(b"survivor");
        vm.rooted(|vm, roots| {
            // SAFETY: `raw` belongs to `vm` and `roots` is its active scope.
            let h = unsafe { Rooted::<Str>::from_value(roots, vm, raw) }.expect("Str");
            vm.collect();
            let gc = vm.no_gc();
            // SAFETY: `h` is rooted by the active scope of `vm`.
            let h = unsafe { h.as_gc(gc) };
            // SAFETY: `h` still points to the same live rooted string.
            assert_eq!(unsafe { h.bytes(gc) }, b"survivor");
        });
    }

}
