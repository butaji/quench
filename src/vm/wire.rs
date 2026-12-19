//! The machine-word protocol of the primitives the Cranelift printer calls directly, and of the
//! handler printer's calls to them. Every word crosses as a `u64`. A prim that returns an `Option`
//! or a `Result` returns a code (`NONE`, `SOME`, `ERR`) and writes its payload to the `Out` its last
//! argument points to: `Wire` encodes such a result, `Decode` reads its payload back at the call.

use super::arith::{Arith, Order};
use crate::heap::table::Grow;
use crate::value::Value;
use crate::vm::frame::Next;

/// A result's payload words beside the returned code.
#[repr(C)]
#[derive(Default)]
pub struct Out {
    pub w0: u64,
    pub w1: u64,
}

/// The codes: an absent option, a present one (and an `Ok`), and an `Err`.
pub const NONE: u64 = 0;
pub const SOME: u64 = 1;
pub const ERR: u64 = 2;

/// A word-sized value, as the word it crosses as.
pub trait Word {
    fn word(self) -> u64;
}

macro_rules! words {
    ($($t:ty),*) => {$(
        impl Word for $t { #[inline(always)] fn word(self) -> u64 { self as u64 } }
    )*};
}
words!(usize, u64, i32, bool, Arith, Order, Grow);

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

/// One or two payload words: a value, or the pair a dispatch continues at.
pub trait Body {
    fn words(self) -> Out;
}
impl<T: Word> Body for T {
    #[inline(always)]
    fn words(self) -> Out {
        Out { w0: self.word(), w1: 0 }
    }
}
impl Body for () {
    #[inline(always)]
    fn words(self) -> Out {
        Out { w0: 0, w1: 0 }
    }
}
impl<A: Word, B: Word> Body for (A, B) {
    #[inline(always)]
    fn words(self) -> Out {
        Out { w0: self.0.word(), w1: self.1.word() }
    }
}

/// A prim's result as its code, the payload written to `out`.
pub trait Wire {
    fn put(self, out: *mut Out) -> u64;
}

impl<T: Word> Wire for T {
    #[inline(always)]
    fn put(self, _: *mut Out) -> u64 {
        self.word()
    }
}

/// Writes the payload and returns the code.
#[inline(always)]
fn coded(out: *mut Out, words: Out, code: u64) -> u64 {
    // SAFETY: the caller passes the address of its result slot.
    unsafe { out.write(words) };
    code
}

impl<B: Body> Wire for Option<B> {
    #[inline(always)]
    fn put(self, out: *mut Out) -> u64 {
        match self {
            Some(b) => coded(out, b.words(), SOME),
            None => NONE,
        }
    }
}

impl<B: Body> Wire for Result<B, ()> {
    #[inline(always)]
    fn put(self, out: *mut Out) -> u64 {
        match self {
            Ok(b) => coded(out, b.words(), SOME),
            Err(()) => ERR,
        }
    }
}

impl<B: Body> Wire for Result<Option<B>, ()> {
    #[inline(always)]
    fn put(self, out: *mut Out) -> u64 {
        match self {
            Ok(Some(b)) => coded(out, b.words(), SOME),
            Ok(None) => NONE,
            Err(()) => ERR,
        }
    }
}

/// A payload read back from a code and its slot: the type a printed call's result is bound to.
pub trait Decode: Sized {
    fn decode(code: u64, out: &Out) -> Self;
}

impl Decode for () {
    #[inline(always)]
    fn decode(_: u64, _: &Out) -> Self {}
}
impl Decode for bool {
    #[inline(always)]
    fn decode(_: u64, out: &Out) -> Self {
        out.w0 != 0
    }
}
impl Decode for Value {
    #[inline(always)]
    fn decode(_: u64, out: &Out) -> Self {
        Value(out.w0)
    }
}
impl<T> Decode for *mut T {
    #[inline(always)]
    fn decode(_: u64, out: &Out) -> Self {
        out.w0 as *mut T
    }
}
impl<T> Decode for *const T {
    #[inline(always)]
    fn decode(_: u64, out: &Out) -> Self {
        out.w0 as *const T
    }
}
impl Decode for usize {
    #[inline(always)]
    fn decode(_: u64, out: &Out) -> Self {
        out.w0 as usize
    }
}
impl Decode for u64 {
    #[inline(always)]
    fn decode(_: u64, out: &Out) -> Self {
        out.w0
    }
}
impl Decode for i32 {
    #[inline(always)]
    fn decode(_: u64, out: &Out) -> Self {
        out.w0 as i32
    }
}
impl Decode for Next {
    #[inline(always)]
    fn decode(_: u64, out: &Out) -> Self {
        (out.w0 as *const u64, out.w1 as *mut Value)
    }
}
impl<T: Decode> Decode for Option<T> {
    #[inline(always)]
    fn decode(code: u64, out: &Out) -> Self {
        (code != NONE).then(|| T::decode(code, out))
    }
}

/// A primitive the Cranelift printer calls: its address, its argument count, and whether it
/// returns a code with its payload in the slot its last argument points to.
pub struct Callee {
    pub name: &'static str,
    pub addr: usize,
    pub nargs: usize,
    pub coded: bool,
}
