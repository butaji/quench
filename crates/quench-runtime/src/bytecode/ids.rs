//! Interned name and register ids: each family is its own type, so an atom
//! can never index a register file or the other way round. Raw words cross
//! only at encode/decode edges through `from_raw` / `raw`.

use quench_edge::id::Atom as AtomFamily;
use quench_edge::Id;

/// An interned property or binding name.
pub type Atom = Id<AtomFamily>;

/// A frame register number.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Register(u16);

impl Register {
    #[inline]
    pub const fn from_raw(word: u16) -> Self {
        Self(word)
    }

    #[inline]
    pub const fn raw(self) -> u16 {
        self.0
    }

    #[inline]
    pub const fn index(self) -> usize {
        self.0 as usize
    }

    /// The register `offset` places after this one (windows, argument runs).
    #[inline]
    pub const fn offset(self, offset: u16) -> Self {
        Self(self.0 + offset)
    }
}

/// Register indices widen losslessly for the signed displacement of a frame access.
impl From<Register> for i32 {
    #[inline]
    fn from(register: Register) -> Self {
        Self::from(register.raw())
    }
}

quench_edge::dense_key!(Register(u16));
