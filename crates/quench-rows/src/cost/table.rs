//! Calibration rows define both the typed keys and their values. The table is
//! indexed only by keys of the matching dimension.

use super::quantities::{Bytes, Ir};

macro_rules! cost_table {
    (
        Ir { $( $work:ident $ir:literal )+ }
        Bytes { $( $resident:ident $bytes:literal )+ }
        CompileWallShare $share:literal
    ) => {
        /// Work priced in retired instructions.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum CostKind { $( $work, )+ }

        /// Resident code priced in bytes.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum ByteCost { $( $resident, )+ }

        /// The seeds and their units come from the same rows as the keys.
        pub const CALIBRATED: CostTable = CostTable {
            work: [$( Ir($ir), )+],
            resident: [$( Bytes($bytes), )+],
            compile_wall_share: $share,
        };

        impl CostKind {
            pub const COUNT: usize = [$( stringify!($work), )+].len();
        }

        impl ByteCost {
            pub const COUNT: usize = [$( stringify!($resident), )+].len();
        }
    };
}

include!("../cost_table.txt");

/// The calibrated costs used by every tier. A key determines the unit at compile time.
///
/// ```compile_fail
/// use quench_rows::cost::{ByteCost, CALIBRATED};
/// CALIBRATED.ir(ByteCost::BytesPerOpFull);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CostTable {
    work: [Ir; CostKind::COUNT],
    resident: [Bytes; ByteCost::COUNT],
    compile_wall_share: u64,
}

impl CostTable {
    pub const fn ir(&self, kind: CostKind) -> Ir {
        self.work[kind as usize]
    }

    pub const fn bytes(&self, kind: ByteCost) -> Bytes {
        self.resident[kind as usize]
    }

    /// The share of compile time the running program waits for, in parts per thousand.
    pub const fn compile_wall_share(&self) -> u64 {
        self.compile_wall_share
    }

    pub const fn with_ir(mut self, kind: CostKind, value: Ir) -> Self {
        self.work[kind as usize] = value;
        self
    }

    pub const fn with_bytes(mut self, kind: ByteCost, value: Bytes) -> Self {
        self.resident[kind as usize] = value;
        self
    }

    pub const fn with_compile_wall_share(mut self, per_mille: u64) -> Self {
        self.compile_wall_share = per_mille;
        self
    }
}
