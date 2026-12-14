//! The checked object formats feed one row representation.

/// A relocation of a row: the field's offset in the row's code, the symbol it names, its hole
/// class (`src/class.rs`, mapped by the format reader) and the addend.
pub struct ObjectReloc<'data> {
    pub offset: usize,
    pub symbol: std::borrow::Cow<'data, str>,
    pub class: u8,
    pub addend: i64,
}

/// A global function of the object: one stencil row.
pub struct ObjectRow<'data> {
    pub name: String,
    pub code: &'data [u8],
    pub relocs: Vec<ObjectReloc<'data>>,
}

/// Row functions are the global functions that are not Rust-mangled helpers.
pub fn is_row_name(name: &str) -> bool {
    !name.starts_with("_R")
}
