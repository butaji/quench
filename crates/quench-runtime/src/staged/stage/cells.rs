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
