//! Machine images of the representation and lifetime facts.

/// The machine image of a representation fact: how one value sits in a register.
/// A Block value has exactly one Slot; a representation change is a fact change that
/// retires dependents, never a run-time test.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Slot {
    /// Truth value, 0 or 1.
    Bit,
    /// Proven 32-bit integer (JS int32, Wasm i32).
    I32,
    /// Proven 64-bit integer (Lua integer, Wasm i64).
    I64,
    /// IEEE binary64 (JS Number, Lua float, Wasm f64).
    F64,
    /// IEEE binary32 (Wasm f32).
    F32,
    /// Pointer-sized address of a heap, region, static or frame cell.
    Address,
    /// A value whose kind is still open: the engine's value encoding in one word.
    Tagged,
}

impl Slot {
    /// Bytes this slot occupies in memory.
    #[must_use]
    pub const fn bytes(self) -> u32 {
        match self {
            Self::Bit => 1,
            Self::I32 | Self::F32 => 4,
            Self::I64 | Self::F64 | Self::Address | Self::Tagged => 8,
        }
    }
}

/// The machine image of a lifetime fact: where a cell lives and who reclaims it.
/// The fact decides once; the lowering only places.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    /// Never escapes its block: a machine register or spill slot, no memory identity.
    Register,
    /// Lives as long as one activation: a stack slot of the enclosing function.
    Frame,
    /// Lives as long as a region that a dominating block opened: bump allocation, freed with the region.
    Region,
    /// Lives as long as the program: image data (AOT) or an immortal cell (u-jit).
    Static,
    /// Lives until the collector proves it dead.
    Heap,
}

impl Place {
    /// A store into a cell of this place may create an old-to-young edge that the collector must see.
    /// Only the heap has such edges; every other place needs no barrier.
    #[must_use]
    pub const fn needs_barrier(self) -> bool {
        match self {
            Self::Heap => true,
            Self::Register | Self::Frame | Self::Region | Self::Static => false,
        }
    }
}
