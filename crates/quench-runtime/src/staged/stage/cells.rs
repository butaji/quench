//! Cell widths and extensions for staged loads and stores (`Stage::load_cell`, `Stage::store_cell`).

/// Width and extension of a staged memory load.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadCell {
    U8,
    U16,
    U32,
    U64,
    I8,
    I16,
    I32,
    F32,
    F64,
}

use super::super::machine::Lane;

/// Width of a staged memory store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreCell {
    U8,
    U16,
    U32,
    U64,
    F32,
    F64,
}

impl LoadCell {
    /// The trace name of this load.
    pub const fn name(self) -> &'static str {
        match self {
            LoadCell::U8 => "load_u8",
            LoadCell::U16 => "load_u16",
            LoadCell::U32 => "load_u32",
            LoadCell::U64 => "load_u64",
            LoadCell::I8 => "load_i8",
            LoadCell::I16 => "load_i16",
            LoadCell::I32 => "load_i32",
            LoadCell::F32 => "load_f32",
            LoadCell::F64 => "load_f64",
        }
    }
}

impl StoreCell {
    /// Every store cell width in declaration order.
    pub const ALL: [Self; 6] = [
        Self::U8,
        Self::U16,
        Self::U32,
        Self::U64,
        Self::F32,
        Self::F64,
    ];

    /// The single table mapping each store cell width to its trace name and matching load cell.
    const fn info(self) -> (&'static str, LoadCell) {
        match self {
            Self::U8 => ("store_u8", LoadCell::U8),
            Self::U16 => ("store_u16", LoadCell::U16),
            Self::U32 => ("store_u32", LoadCell::U32),
            Self::U64 => ("store_u64", LoadCell::U64),
            Self::F32 => ("store_f32", LoadCell::F32),
            Self::F64 => ("store_f64", LoadCell::F64),
        }
    }

    /// The trace name of this store.
    pub const fn name(self) -> &'static str {
        self.info().0
    }

    /// The load cell of the same width as this store.
    pub const fn as_load(self) -> LoadCell {
        self.info().1
    }
}
