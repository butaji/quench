//! The result protocol of the primitives the Cranelift printer calls directly, and of the handler
//! printer's calls to them. Every word crosses as a `u64`. A prim that returns an `Option` or a
//! `Result` returns a `Coded`: its tag (`NONE`, `SOME`, `ERR`) and its payload word, in two
//! registers under the one `rust-preserve-none` ABI. A caller branches on the tag and decodes the
//! payload from the value word; nothing is written to memory. `Word` is the type of an argument or
//! of a result word, and `Callee` a row of the callee table `qx gen` prints (`qc/rust-ops.qc`).

use crate::heap::table::Grow;
use crate::value::Value;
use crate::vm::Vm;
use crate::vm::arith::{Arith, Order};
use crate::vm::frame::Next;

/// The tags: an absent option, a present one (and an `Ok`), and an `Err`.
pub const NONE: u64 = 0;
pub const SOME: u64 = 1;
pub const ERR: u64 = 2;

/// A coded result: its tag, and the payload word `SOME` carries. A `Next` (a frame's resume point)
/// carries its `pc`; its frame base is the running frame's (`Ci::base`), which the prim has set.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Coded {
    pub tag: u64,
    pub val: u64,
}

impl Coded {
    #[inline(always)]
    pub const fn some(val: u64) -> Self {
        Coded { tag: SOME, val }
    }
}

/// A machine word, as the word it crosses as. Only a word may be a primitive's parameter or result
/// type: the generated callee table requires it of each one (`qx gen`'s callee table), so a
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

/// A payload: the coded result of its `SOME`.
pub trait Body {
    fn coded(self) -> Coded;
}
impl Body for bool {
    #[inline(always)]
    fn coded(self) -> Coded {
        Coded::some(self as u64)
    }
}
impl<T: Word> Body for T {
    #[inline(always)]
    fn coded(self) -> Coded {
        Coded::some(self.word())
    }
}
impl Body for () {
    #[inline(always)]
    fn coded(self) -> Coded {
        Coded::some(0)
    }
}
impl Body for Next {
    #[inline(always)]
    fn coded(self) -> Coded {
        Coded::some(self.0 as u64)
    }
}

/// A prim's result as its coded result.
pub trait Wire {
    fn coded(self) -> Coded;
}

impl<B: Body> Wire for Option<B> {
    #[inline(always)]
    fn coded(self) -> Coded {
        match self {
            Some(b) => b.coded(),
            None => Coded { tag: NONE, val: 0 },
        }
    }
}

impl<B: Body> Wire for Result<B, ()> {
    #[inline(always)]
    fn coded(self) -> Coded {
        match self {
            Ok(b) => b.coded(),
            Err(()) => Coded { tag: ERR, val: 0 },
        }
    }
}

impl<B: Body> Wire for Result<Option<B>, ()> {
    #[inline(always)]
    fn coded(self) -> Coded {
        match self {
            Ok(Some(b)) => b.coded(),
            Ok(None) => Coded { tag: NONE, val: 0 },
            Err(()) => Coded { tag: ERR, val: 0 },
        }
    }
}

/// A payload read back from a coded result: the type a call's result is bound to. A `Next` reads
/// its frame base off the running frame.
pub trait Decode: Sized {
    fn decode(c: Coded, vm: &Vm) -> Self;
}

impl Decode for () {
    #[inline(always)]
    fn decode(_: Coded, _: &Vm) -> Self {}
}
impl Decode for bool {
    #[inline(always)]
    fn decode(c: Coded, _: &Vm) -> Self {
        c.val != 0
    }
}
impl Decode for Value {
    #[inline(always)]
    fn decode(c: Coded, _: &Vm) -> Self {
        Value(c.val)
    }
}
impl<T> Decode for *mut T {
    #[inline(always)]
    fn decode(c: Coded, _: &Vm) -> Self {
        c.val as *mut T
    }
}
impl Decode for usize {
    #[inline(always)]
    fn decode(c: Coded, _: &Vm) -> Self {
        c.val as usize
    }
}
impl Decode for Next {
    #[inline(always)]
    fn decode(c: Coded, vm: &Vm) -> Self {
        // SAFETY: the running frame's record is live; a `Next` is the record a call pushed.
        (c.val as *const u64, unsafe { (*vm.ci).base })
    }
}
impl<T: Decode> Decode for Option<T> {
    #[inline(always)]
    fn decode(c: Coded, vm: &Vm) -> Self {
        (c.tag != NONE).then(|| T::decode(c, vm))
    }
}

/// The physical result of a primitive call. Coded calls return their `Coded`.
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
    /// Input words including the receiver.
    pub nargs: usize,
    pub result: Return,
}

/// A coded prim from one definition, in two forms. The typed body `$typed` is a Rust method returning
/// its `Option` or `Result`, which a Rust caller (a printed handler, once inlined) matches on. The
/// entry `$name` is the `rust-preserve-none` function the Cranelift printer and the callee table call;
/// it returns the body's `Coded` in two registers.
macro_rules! coded_prim {
    ($(#[$m:meta])* fn $name:ident => $typed:ident(&mut $s:ident $(, $p:ident : $t:ty)*) -> $ret:ty $body:block) => {
        $(#[$m])*
        pub(crate) fn $typed(&mut $s $(, $p: $t)*) -> $ret $body

        #[inline]
        pub(crate) extern "rust-preserve-none" fn $name(&mut $s $(, $p: $t)*) -> $crate::vm::abi::Coded {
            $crate::vm::abi::Wire::coded($s.$typed($($p),*))
        }
    };
}
pub(crate) use coded_prim;
