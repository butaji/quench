//! The ids a program set numbers: a text's and a constant's, global across the files of the set. Only the set
//! (`ProgramSet`) makes one from a file's index; every other reader takes the id it is given.

/// A string's id in the set's text table. Ids are global: only file 0's are its pool indices.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TextId(u32);

impl TextId {
    /// The id of text-table position `index`.
    pub const fn new(index: u32) -> Self {
        Self(index)
    }

    /// The position of the id in the set's text table.
    pub const fn index(self) -> u32 {
        self.0
    }
}

/// A constant's id in the set's constant table. An id names the constant of the file that holds its pool index, so
/// it decodes under that file's context (`ProgramSet::constant_at`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ConstantId(u32);

impl ConstantId {
    /// The id of global constant position `index`.
    pub const fn new(index: u32) -> Self {
        Self(index)
    }

    /// The pool index the id names, in the program that holds it.
    pub const fn index(self) -> u32 {
        self.0
    }
}

impl quench_edge::DenseKey for TextId {
    #[inline]
    fn index(self) -> usize {
        self.0 as usize
    }

    #[inline]
    fn from_index(index: usize) -> Self {
        Self::new(index as u32)
    }
}

impl quench_edge::DenseKey for ConstantId {
    #[inline]
    fn index(self) -> usize {
        self.0 as usize
    }

    #[inline]
    fn from_index(index: usize) -> Self {
        Self::new(index as u32)
    }
}
