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

    pub fn has(self, mode: Modes) -> bool {
        self.0 & mode.0 != 0
    }

    pub fn bits(self) -> u32 {
        self.0
    }

    pub fn from_bits(bits: u32) -> Modes {
        Modes(bits)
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
