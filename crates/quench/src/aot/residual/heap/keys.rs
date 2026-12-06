//! The atoms of the property keys the residual answers by name, resolved once from a program's atom table: a
//! read or a store then decides by the atom it holds, never by the text of a guest name.
use quench_runtime::bytecode::AtomTable;

/// The atom each key holds in the program, or `None` where the program's table does not intern the name (no field
/// read of the program can then carry it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::aot::residual) struct InternedKeys {
    pub(in crate::aot::residual) length: Option<u32>,
    pub(in crate::aot::residual) push: Option<u32>,
    pub(in crate::aot::residual) pop: Option<u32>,
    pub(in crate::aot::residual) join: Option<u32>,
    pub(in crate::aot::residual) input: Option<u32>,
    pub(in crate::aot::residual) crlf_delay: Option<u32>,
}

impl InternedKeys {
    /// The keys of `atoms`, each found once: the program's atom table is immutable, so its ids stay valid.
    pub(in crate::aot::residual) fn of(atoms: &AtomTable) -> Self {
        let find = |name: &str| {
            atoms
                .iter()
                .position(|text| text == name)
                .map(|index| index as u32)
        };
        Self {
            length: find("length"),
            push: find("push"),
            pop: find("pop"),
            join: find("join"),
            input: find("input"),
            crlf_delay: find("crlfDelay"),
        }
    }
}
