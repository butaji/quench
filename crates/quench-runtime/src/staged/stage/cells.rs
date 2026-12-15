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
    /// The trace name and the machine lane this store writes: one row per width, so the name and the lane
    /// are read from the same case.
    const fn row(self) -> (&'static str, Lane) {
        match self {
            StoreCell::U8 => ("store_u8", Lane::I8),
            StoreCell::U16 => ("store_u16", Lane::I16),
            StoreCell::U32 => ("store_u32", Lane::I32),
            StoreCell::U64 => ("store_u64", Lane::I64),
            StoreCell::F32 => ("store_f32", Lane::F32),
            StoreCell::F64 => ("store_f64", Lane::F64),
        }
    }

    /// The trace name of this store.
    pub const fn name(self) -> &'static str {
        self.row().0
    }

    /// The machine lane this store writes.
    pub const fn lane(self) -> Lane {
        self.row().1
    }
}
