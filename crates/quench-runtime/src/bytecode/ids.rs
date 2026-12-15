//! Interned name and register ids: each family is its own type, so an atom
//! can never index a register file or the other way round. Raw words cross
//! only at encode/decode edges through `from_raw` / `raw`.

/// An interned property or binding name.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Atom(u32);

impl Atom {
    pub const fn from_raw(word: u32) -> Self {
        Self(word)
    }

    pub const fn raw(self) -> u32 {
        self.0
    }

    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

/// A frame register number.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Register(u16);

impl Register {
    pub const fn from_raw(word: u16) -> Self {
        Self(word)
    }

    pub const fn raw(self) -> u16 {
        self.0
    }

    pub const fn index(self) -> usize {
        self.0 as usize
    }

    /// The register `offset` places after this one (windows, argument runs).
    pub const fn offset(self, offset: u16) -> Self {
        Self(self.0 + offset)
    }
}

/// A register as a frame slot index.
impl From<Register> for usize {
    fn from(register: Register) -> Self {
        register.index()
    }
}

/// A register as an operand word (a compiled tier's immediate).
impl From<Register> for u64 {
    fn from(register: Register) -> Self {
        u64::from(register.0)
    }
}
