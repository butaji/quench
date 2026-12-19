//! The machine-word protocol of the primitives the Cranelift printer calls directly, and of the
//! handler printer's calls to them. Every word crosses as a `u64`. A prim that returns an `Option`
//! or a `Result` returns a code (`NONE`, `SOME`, `ERR`) and writes its payload to the `Out` its last
//! argument points to: `Wire` encodes such a result, `Decode` reads its payload back at the call.
//! `Out<T>` names the payload type `T` the prim's row declares (`qc/ops/prims.qc`), so a prim, its
//! Cranelift callee and its printed callers agree on it at compile time.

use std::marker::PhantomData;

use crate::value::Value;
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

/// A word-sized value, as the word it crosses as.
pub trait Word {
    fn word(self) -> u64;
}

impl Word for usize {
    #[inline(always)]
    fn word(self) -> u64 {
        self as u64
    }
}
impl Word for u64 {
    #[inline(always)]
    fn word(self) -> u64 {
        self
    }
}
impl Word for bool {
    #[inline(always)]
    fn word(self) -> u64 {
        self as u64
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

/// A call from Rust: the prim `call` runs, its code and slot read back by `read`.
#[inline(always)]
pub(crate) fn call_coded<T, R>(call: impl FnOnce(*mut Out<T>) -> u64, read: impl FnOnce(u64, &Out<T>) -> R) -> R {
    let mut out = Out::default();
    let code = call(&mut out);
    read(code, &out)
}

/// A `Result` payload of a call: `ERR` is the error.
#[inline(always)]
pub(crate) fn ok<T: Decode>(code: u64, out: &Out<T>) -> Result<T, ()> {
    if code == ERR { Err(()) } else { Ok(T::decode(code, out)) }
}

/// An `Option` payload of a call: `NONE` is absent.
#[inline(always)]
pub(crate) fn some<T: Decode>(code: u64, out: &Out<T>) -> Option<T> {
    (code != NONE).then(|| T::decode(code, out))
}

/// A `Result` of an `Option` payload of a call.
#[inline(always)]
pub(crate) fn ok_some<T: Decode>(code: u64, out: &Out<Option<T>>) -> Result<Option<T>, ()> {
    if code == ERR { Err(()) } else { Ok(Option::decode(code, out)) }
}

/// A primitive the Cranelift printer calls: its address, its argument count, and whether it
/// returns a code with its payload in the slot its last argument points to.
pub struct Callee {
    pub name: &'static str,
    pub addr: usize,
    pub nargs: usize,
    pub coded: bool,
}
