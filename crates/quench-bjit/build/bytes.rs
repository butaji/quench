//! The checked object formats feed one row representation.

use super::{Arch, Family, elf, macho};

/// A relocation of a row: the field's offset in the row's code, the symbol it names, its hole
/// class (`src/class.rs`, mapped by the format reader) and the addend.
pub struct ObjectReloc<'data> {
    pub offset: usize,
    pub symbol: std::borrow::Cow<'data, str>,
    pub class: u8,
    pub addend: i64,
}

/// A global function of the object: one stencil row.
pub struct ObjectRow<'data, 'row> {
    pub name: String,
    pub code: &'data [u8],
    pub relocs: &'row [ObjectReloc<'data>],
}

/// The supported object formats determine both the compiler flags and the reader.
/// Mach-O stencils currently have only an AArch64 ABI.
#[derive(Clone, Copy)]
pub(super) enum StencilTarget {
    Elf(Arch),
    MachOArm64,
}

impl StencilTarget {
    pub(super) fn arch(self) -> Arch {
        match self {
            Self::Elf(arch) => arch,
            Self::MachOArm64 => Arch::Aarch64,
        }
    }

    pub(super) fn visit_rows<'data>(
        self,
        data: &'data [u8],
        visit: impl for<'row> FnMut(ObjectRow<'data, 'row>),
    ) {
        match self {
            Self::Elf(_) => elf::visit_rows(data, visit),
            Self::MachOArm64 => macho::visit_rows(data, visit),
        }
    }

    /// Step symbols carry their extents. Direct calls retain separate sections because
    /// sharing their text changes LLVM's branch layout.
    pub(super) fn section_flag(self, family: Family) -> Option<&'static str> {
        match (self, family) {
            (Self::Elf(Arch::X86_64), Family::Js(_)) => Some("-Zfunction-sections=no"),
            _ => None,
        }
    }
}
