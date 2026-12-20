//! The machine-word protocol of the primitives the Cranelift printer calls directly, and of the
//! handler printer's calls to them. Every word crosses as a `u64`. A prim that returns an `Option`
//! or a `Result` returns a code (`NONE`, `SOME`, `ERR`) and writes its payload to the `Out` its last
//! argument points to: `Wire` encodes such a result, `Decode` reads its payload back at the call.
//! `Out<T>` names the payload type `T` the prim's row declares (`qc/ops/prims.qc`), so a prim, its
//! Cranelift callee and its printed callers agree on it at compile time.

use std::marker::PhantomData;

use crate::heap::table::Grow;
use crate::value::Value;
use crate::vm::arith::{Arith, Order};
use crate::vm::frame::Next;

/// A result's payload words, typed by the payload `T` they carry.
#[repr(C)]
pub struct Out<T> {
    pub w0: u64,
    pub w1: u64,
    payload: PhantomData<fn() -> T>,
}

impl<T> Out<T> {
    #[inline(always)]
    pub fn new(w0: u64, w1: u64) -> Self {
        Out { w0, w1, payload: PhantomData }
    }
}

impl<T> Default for Out<T> {
    #[inline(always)]
    fn default() -> Self {
        Self::new(0, 0)
    }
}

/// The codes: an absent option, a present one (and an `Ok`), and an `Err`.
pub const NONE: u64 = 0;
pub const SOME: u64 = 1;
pub const ERR: u64 = 2;

/// A machine word, as the word it crosses as. Only a word may be a primitive's parameter or result
/// type: the generated callee table requires it of each one (`qc-macro/src/defop/callee.rs`), so a
/// narrow type (a bool, an i32, a u8 enum) fails to compile.
pub trait Word {
    fn word(self) -> u64;
}

macro_rules! word_as {
    ($($t:ty),*) => {$(
        impl Word for $t {
            #[inline(always)]
            fn word(self) -> u64 {
                self as u64
            }
        }
    )*};
}
word_as!(usize, u64, i64, Arith, Order, Grow);

impl<T> Word for &mut T {
    #[inline(always)]
    fn word(self) -> u64 {
        self as *mut T as u64
    }
}
impl Word for Value {
    #[inline(always)]
    fn word(self) -> u64 {
        self.0
    }
}
impl<T> Word for *mut T {
    #[inline(always)]
    fn word(self) -> u64 {
        self as u64
    }
}
impl<T> Word for *const T {
    #[inline(always)]
    fn word(self) -> u64 {
        self as u64
    }
}

/// A payload's words.
pub trait Body {
    fn words(self) -> (u64, u64);
}
impl Body for bool {
    #[inline(always)]
    fn words(self) -> (u64, u64) {
        (self as u64, 0)
    }
}
impl<T: Word> Body for T {
    #[inline(always)]
    fn words(self) -> (u64, u64) {
        (self.word(), 0)
    }
}
impl Body for () {
    #[inline(always)]
    fn words(self) -> (u64, u64) {
        (0, 0)
    }
}
impl<A: Word, B: Word> Body for (A, B) {
    #[inline(always)]
    fn words(self) -> (u64, u64) {
        (self.0.word(), self.1.word())
    }
}

/// A prim's result as its code, the payload written to `out`. The payload type is the slot's.
pub trait Wire<T> {
    fn put(self, out: *mut Out<T>) -> u64;
}

/// A prim's result, computed by `body` (where its `?` short-circuits), as its code and payload.
#[inline(always)]
pub(crate) fn encode<T, W: Wire<T>>(out: *mut Out<T>, body: impl FnOnce() -> W) -> u64 {
    body().put(out)
}

/// The payload a body's `Option` or `Result` carries: the `T` its slot is typed by.
pub trait Coded {
    type Pay;
}
impl<B> Coded for Option<B> {
    type Pay = B;
}
impl<B> Coded for Result<B, ()> {
    type Pay = B;
}

/// A coded prim from one definition, in two forms. The typed body `$typed` is a Rust method returning
/// its `Option` or `Result`, which a Rust caller (a printed handler, once inlined) receives in
/// registers. The entry `$name` is the `rust-preserve-none` function the Cranelift printer and the
/// callee table call with the `Out` slot the row names; it inlines the body and encodes its result.
macro_rules! coded_prim {
    ($(#[$m:meta])* fn $name:ident => $typed:ident(&mut $s:ident $(, $p:ident : $t:ty)*) -> $ret:ty $body:block) => {
        $(#[$m])*
        pub(crate) fn $typed(&mut $s $(, $p: $t)*) -> $ret $body

        #[inline]
        pub(crate) extern "rust-preserve-none" fn $name(&mut $s $(, $p: $t)*, out: *mut $crate::vm::wire::Out<<$ret as $crate::vm::wire::Coded>::Pay>) -> u64 {
            $crate::vm::wire::encode(out, || $s.$typed($($p),*))
        }
    };
}
pub(crate) use coded_prim;

/// Writes the payload and returns the code.
#[inline(always)]
fn coded<T>(out: *mut Out<T>, (w0, w1): (u64, u64), code: u64) -> u64 {
    // SAFETY: the caller passes the address of its result slot.
    unsafe { out.write(Out::new(w0, w1)) };
    code
}

impl<B: Body> Wire<B> for Option<B> {
    #[inline(always)]
    fn put(self, out: *mut Out<B>) -> u64 {
        match self {
            Some(b) => coded(out, b.words(), SOME),
            None => NONE,
        }
    }
}

impl<B: Body> Wire<B> for Result<B, ()> {
    #[inline(always)]
    fn put(self, out: *mut Out<B>) -> u64 {
        match self {
            Ok(b) => coded(out, b.words(), SOME),
            Err(()) => ERR,
        }
    }
}

impl<B: Body> Wire<Option<B>> for Result<Option<B>, ()> {
    #[inline(always)]
    fn put(self, out: *mut Out<Option<B>>) -> u64 {
        match self {
            Ok(Some(b)) => coded(out, b.words(), SOME),
            Ok(None) => NONE,
            Err(()) => ERR,
        }
    }
}

/// A payload read back from a code and its slot: the type a call's result is bound to.
pub trait Decode: Sized {
    fn decode(code: u64, out: &Out<Self>) -> Self;
}

impl Decode for () {
    #[inline(always)]
    fn decode(_: u64, _: &Out<Self>) -> Self {}
}
impl Decode for bool {
    #[inline(always)]
    fn decode(_: u64, out: &Out<Self>) -> Self {
        out.w0 != 0
    }
}
impl Decode for Value {
    #[inline(always)]
    fn decode(_: u64, out: &Out<Self>) -> Self {
        Value(out.w0)
    }
}
impl<T> Decode for *mut T {
    #[inline(always)]
    fn decode(_: u64, out: &Out<Self>) -> Self {
        out.w0 as *mut T
    }
}
impl Decode for usize {
    #[inline(always)]
    fn decode(_: u64, out: &Out<Self>) -> Self {
        out.w0 as usize
    }
}
impl Decode for Next {
    #[inline(always)]
    fn decode(_: u64, out: &Out<Self>) -> Self {
        (out.w0 as *const u64, out.w1 as *mut Value)
    }
}
impl<T: Decode> Decode for Option<T> {
    #[inline(always)]
    fn decode(code: u64, out: &Out<Self>) -> Self {
        (code != NONE).then(|| T::decode(code, &Out::new(out.w0, out.w1)))
    }
}

/// The physical result of a primitive call. Coded calls take a trailing Out pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Return {
    Effect,
    Word,
    Coded,
}

#[derive(Clone, Copy)]
pub struct Callee {
    pub name: &'static str,
    pub addr: usize,
    /// Input words including the receiver, excluding the output slot.
    pub nargs: usize,
    pub result: Return,
}
