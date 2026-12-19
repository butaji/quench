//! The primitives' face for the dev-time Cranelift printer (feature `clif`): every word
//! crosses as a `u64` and converts back to the Rust type the prim's own signature names
//! (`FromWord`), and every result converts to words (`Wire`). Nothing here is written per
//! primitive: `qc_ops!` prints one shim per `defprim` and rustc infers the types.

use super::Vm;
use super::arith::{Arith, Order};
use crate::heap::table::Grow;
use crate::value::Value;

/// A result's payload words beside the returned code.
#[repr(C)]
pub struct Out {
    pub w0: u64,
    pub w1: u64,
}

/// How a prim is called: directly, taking and returning machine words; through a shim that takes
/// the result slot first and returns the word itself; or through a shim returning a code, with the
/// payload in the slot.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    Direct,
    Word,
    Coded,
}

/// The code of an absent option, a present one (and an `Ok`), and an `Err`.
pub const NONE: u64 = 0;
pub const SOME: u64 = 1;
pub const ERR: u64 = 2;

/// A word-sized argument type, rebuilt from the word the shim received.
pub trait FromWord {
    fn from_word(w: u64) -> Self;
}

/// A word-sized result.
pub trait Word {
    fn word(self) -> u64;
}

macro_rules! words {
    ($($t:ty),*) => {$(
        impl FromWord for $t { #[inline(always)] fn from_word(w: u64) -> $t { w as $t } }
        impl Word for $t { #[inline(always)] fn word(self) -> u64 { self as u64 } }
    )*};
}
words!(usize, u64, i32);

/// `bool` crosses as `0` or `1`.
impl FromWord for bool {
    #[inline(always)]
    fn from_word(w: u64) -> bool {
        w as u8 != 0
    }
}
impl Word for bool {
    #[inline(always)]
    fn word(self) -> u64 {
        self as u64
    }
}

/// The fieldless `repr(u8)` enums cross as their discriminant.
macro_rules! discriminants {
    ($($t:ty),*) => {$(
        // SAFETY: the word is a discriminant the printer took from a `Path as u64`.
        impl FromWord for $t { #[inline(always)] fn from_word(w: u64) -> $t { unsafe { std::mem::transmute(w as u8) } } }
        impl Word for $t { #[inline(always)] fn word(self) -> u64 { self as u64 } }
    )*};
}
discriminants!(Arith, Order, Grow);

impl FromWord for Value {
    #[inline(always)]
    fn from_word(w: u64) -> Value {
        Value(w)
    }
}
impl Word for Value {
    #[inline(always)]
    fn word(self) -> u64 {
        self.0
    }
}
impl<T> FromWord for *mut T {
    #[inline(always)]
    fn from_word(w: u64) -> *mut T {
        w as *mut T
    }
}
impl<T> FromWord for *const T {
    #[inline(always)]
    fn from_word(w: u64) -> *const T {
        w as *const T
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
impl<'a> FromWord for &'a mut Vm {
    #[inline(always)]
    fn from_word(w: u64) -> &'a mut Vm {
        // SAFETY: the handler passes the running `Vm`.
        unsafe { &mut *(w as *mut Vm) }
    }
}
impl<'a> FromWord for &'a Vm {
    #[inline(always)]
    fn from_word(w: u64) -> &'a Vm {
        // SAFETY: as above.
        unsafe { &*(w as *const Vm) }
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

/// A prim's result as the shim returns it.
pub trait Wire {
    const SHAPE: Shape;
    fn put(self, out: *mut Out) -> u64;
}

impl<T: Word> Wire for T {
    const SHAPE: Shape = Shape::Word;
    #[inline(always)]
    fn put(self, _: *mut Out) -> u64 {
        self.word()
    }
}

/// Writes the payload and returns the code.
#[inline(always)]
fn coded(out: *mut Out, words: Out, code: u64) -> u64 {
    // SAFETY: the printer passes the address of its result slot.
    unsafe { out.write(words) };
    code
}

impl<B: Body> Wire for Option<B> {
    const SHAPE: Shape = Shape::Coded;
    #[inline(always)]
    fn put(self, out: *mut Out) -> u64 {
        match self {
            Some(b) => coded(out, b.words(), SOME),
            None => NONE,
        }
    }
}

impl<B: Body> Wire for Result<B, ()> {
    const SHAPE: Shape = Shape::Coded;
    #[inline(always)]
    fn put(self, out: *mut Out) -> u64 {
        match self {
            Ok(b) => coded(out, b.words(), SOME),
            Err(()) => ERR,
        }
    }
}

impl<B: Body> Wire for Result<Option<B>, ()> {
    const SHAPE: Shape = Shape::Coded;
    #[inline(always)]
    fn put(self, out: *mut Out) -> u64 {
        match self {
            Ok(Some(b)) => coded(out, b.words(), SOME),
            Ok(None) => NONE,
            Err(()) => ERR,
        }
    }
}

impl Wire for () {
    const SHAPE: Shape = Shape::Word;
    #[inline(always)]
    fn put(self, _: *mut Out) -> u64 {
        0
    }
}

/// One shim of the table `qc_ops!` prints.
pub struct Shim {
    pub name: &'static str,
    pub addr: usize,
    pub nargs: usize,
    pub shape: Shape,
}

macro_rules! shape_of {
    ($($name:ident($($a:ident),*)),*) => {$(
        pub fn $name<R: Wire>(_: fn($($a),*) -> R) -> Shape { R::SHAPE }
    )*};
}
#[allow(non_camel_case_types)]
type u = u64;
shape_of!(shape0(), shape1(u), shape2(u, u), shape3(u, u, u), shape4(u, u, u, u), shape5(u, u, u, u, u), shape6(u, u, u, u, u, u), shape7(u, u, u, u, u, u, u));
