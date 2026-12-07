//! Lowering modes: program-wide decisions that cost the lowered code something, so each is on
//! only when some chunk of the program demands it (`lib.rs` `lower_program`). One word holds
//! them, which the running program passes to the WebAssembly `compile` for chunks `load` makes.

/// A set of lowering modes, packed one bit per mode.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Modes(u32);

impl Modes {
    /// Functions that call out carry generator twins (`emit/twin.rs`): a chunk mentions the
    /// global `coroutine`.
    pub const TWINS: Modes = Modes(1);
    /// Globals resolve through each closure's own environment (5.1 §2.9): a chunk names
    /// `setfenv` or `module`, or at run time `setfenv` has run. A function lowered without it
    /// keeps the global table as its environment: `getfenv` reports `$G` for it and `setfenv`
    /// refuses it.
    pub const ENVIRONMENTS: Modes = Modes(2);
    /// Every mode: the highest decides how many bits of an options word the modes take.
    const ALL: Modes = Modes(Self::TWINS.0 | Self::ENVIRONMENTS.0);

    pub fn has(self, mode: Modes) -> bool {
        self.0 & mode.0 != 0
    }

    pub fn bits(self) -> u32 {
        self.0
    }
}

impl std::ops::BitOr for Modes {
    type Output = Modes;
    fn bitor(self, other: Modes) -> Modes {
        Modes(self.0 | other.0)
    }
}

impl std::ops::BitOrAssign for Modes {
    fn bitor_assign(&mut self, other: Modes) {
        self.0 |= other.0;
    }
}

/// How one chunk is lowered: the program's modes and the chunk's index in the library's chunk
/// table (`$chunks`), which its functions' debug descriptors name. The running program passes
/// both to the WebAssembly `compile` as one word: the index above the mode bits.
#[derive(Clone, Copy, Default, Debug)]
pub struct Options {
    pub modes: Modes,
    pub chunk: u32,
}

impl Options {
    /// The bits of the word that hold the modes; the chunk index fills the rest.
    pub const MODE_BITS: u32 = u32::BITS - Modes::ALL.0.leading_zeros();

    pub fn from_word(word: u32) -> Options {
        Options { modes: Modes(word & Modes::ALL.0), chunk: word >> Self::MODE_BITS }
    }
}
