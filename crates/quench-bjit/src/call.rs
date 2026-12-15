//! The call rows (`stencils/call_rows.rs`) as a planner names them: which row, and its stencil.
//! The contracts (registers, stack, holes, successors) are the doc of `call_rows.rs`; the
//! record the direct rows read is `call_record::CallRecord`.

use crate::Stencil;
use quench_facts::call_facts::MAX_DIRECT_ARGC;
use crate::numeric::Place;
use std::sync::OnceLock;

/// A call row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CallRow {
    /// The helper call: value holes 0 (the call pc) and 1 (the helper's address); successors
    /// NEXT (completed), TAKEN (a step that branched), EXIT0 (missed: leave at the pc, no spill),
    /// EXIT1 (leave with (status, word) in the first two pinned ints: `LEAVE_STATUS`).
    /// Packed rows receive the decoded instruction. Linked rows call a symbol in an image.
    Helper { packed: bool, linked: bool },
    /// The direct call of `argc` arguments (at most `MAX_DIRECT_ARGC`) through an entry cell:
    /// value hole 0 is the `CallRecord`'s address; successors NEXT (refused: the helper row),
    /// TAKEN (completed), EXIT0 (a leave inside the callee, `LEAVE_STATUS`). `checked` compares the
    /// callee register with the record's callee; the unchecked row (a callee a Stable fact holds, whose
    /// change retires the body) does not read the register. `pinned` says a leading argument is passed
    /// from a pinned register (the row reads the record's places); else every argument is in the window
    /// and the `_window` row, which reads no places, is named (argc 0 has only the general row).
    Direct {
        argc: u8,
        this: ThisRow,
        checked: bool,
        pinned: bool,
    },
    /// The pinned register `Place::Pin` or `Place::PinF` back from the tagged word a spill wrote
    /// to the frame slot at hole 0; successor NEXT.
    Reload(Place),
    /// The unconditional leave at the instruction: successor EXIT0 alone, every register as it
    /// came (the exit stub writes the live pinned ones back).
    Here,
}

/// How a direct row binds the callee's `this`: the receiver as it is (strict), boxed or the
/// global for nullish (sloppy), or none for an arrow, whose body reads its environment's (lexical).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ThisRow {
    Strict,
    Sloppy,
    Lexical,
}

/// The routine a leave through a (status, word) pair ends in (`stencils/call_rows.rs`).
pub const LEAVE_STATUS: &str = "leave_status";

impl CallRow {
    /// Only Apple arm64 images require a branch relocation for the helper address.
    pub fn helper(packed: bool, symbolic: bool) -> Self {
        Self::Helper {
            packed,
            linked: symbolic && cfg!(all(target_arch = "aarch64", target_vendor = "apple")),
        }
    }

    /// The row's symbol in the stencil object, or why no such row exists.
    pub fn name(self) -> Result<String, String> {
        match self {
            CallRow::Helper { packed, linked } => {
                let words = if packed { "_packed" } else { "" };
                let binding = if linked { "_linked" } else { "" };
                Ok(format!("call_helper{words}{binding}"))
            }
            CallRow::Here => Ok("exit_here".to_string()),
            CallRow::Direct {
                argc,
                this,
                checked,
                pinned,
            } if usize::from(argc) <= MAX_DIRECT_ARGC => {
                let mode = match this {
                    ThisRow::Strict => "strict",
                    ThisRow::Sloppy => "sloppy",
                    ThisRow::Lexical => "lexical",
                };
                let window = if pinned || argc == 0 { "" } else { "_window" };
                Ok(format!(
                    "call_direct_a{argc}_{mode}{}{window}",
                    if checked { "" } else { "_unchecked" }
                ))
            }
            CallRow::Reload(place @ (Place::Pin(_) | Place::PinF(_))) => {
                Ok(format!("reload_{}", place.code()))
            }
            other => Err(format!("no call row {other:?}")),
        }
    }
}

/// The stencil of `row`, built at compile time by rustc and shared for the life of the process.
pub fn stencil(row: CallRow) -> Result<&'static Stencil, String> {
    static TABLE: crate::rustc::Memo<CallRow> = OnceLock::new();
    crate::rustc::memoized(&TABLE, row, || {
        let name = row.name()?;
        crate::rustc::stencil(&name).ok_or_else(|| format!("no stencil row {name}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::call_record::{DirectHole, HelperHole};
    use crate::{EXIT, NEXT, TAKEN};

    fn rows() -> Vec<CallRow> {
        let direct = (0..=MAX_DIRECT_ARGC as u8).flat_map(|argc| {
            [ThisRow::Strict, ThisRow::Sloppy, ThisRow::Lexical]
                .into_iter()
                .flat_map(move |this| {
                    [true, false].into_iter().flat_map(move |checked| {
                        [true, false].map(move |pinned| CallRow::Direct {
                            argc,
                            this,
                            checked,
                            pinned,
                        })
                    })
                })
        });
        let pins = (0..crate::PINNED as u8)
            .map(Place::Pin)
            .chain((0..crate::PINNED_F as u8).map(Place::PinF))
            .map(CallRow::Reload);
        [
            CallRow::helper(false, false),
            CallRow::helper(true, false),
            CallRow::Here,
        ]
        .into_iter()
        .chain(direct)
        .chain(pins)
        .collect()
    }

    /// A hole can be encoded as a relocation or an immediate.
    fn edges_and_holes(stencil: &Stencil) -> (Vec<u32>, Vec<u32>) {
        let (successors, values): (Vec<_>, Vec<_>) = stencil
            .relocs
            .iter()
            .partition(|r| crate::class::is_successor(r.class));
        (
            successors.iter().map(|r| r.index).collect(),
            values
                .iter()
                .map(|r| r.index)
                .chain(stencil.imm32.iter().map(|field| field.index))
                .collect(),
        )
    }

    /// The helper rows: successors NEXT, TAKEN, EXIT and EXIT + 1; holes 0 and 1, and 2 and 3 when packed.
    fn assert_helper_contract(packed: bool, successors: &[u32], values: &[u32]) {
        assert!(
            [NEXT, TAKEN, EXIT, EXIT + 1]
                .iter()
                .all(|s| successors.contains(s)),
            "{successors:?}"
        );
        let has = |hole: HelperHole| values.contains(&(hole as u32));
        assert!(
            has(HelperHole::CallPc) && has(HelperHole::Helper),
            "{values:?}"
        );
        if packed {
            assert!(
                has(HelperHole::PackedFirst) && has(HelperHole::PackedImm),
                "{values:?}"
            );
        }
    }

    /// The direct rows: successors NEXT, TAKEN and EXIT; the record address and the call pc are the holes.
    fn assert_direct_contract(successors: &[u32], values: &[u32]) {
        assert!(
            [NEXT, TAKEN, EXIT].iter().all(|s| successors.contains(s)),
            "{successors:?}"
        );
        assert!(
            values.contains(&(DirectHole::Record as u32))
                && values.iter().all(|v| *v <= DirectHole::CallPc as u32),
            "the record address and the call pc are the value holes: {values:?}"
        );
    }

    /// Every row the planner can name was built, and its successors and holes are the contract's.
    #[test]
    fn every_call_row_is_built_with_its_contract_holes() {
        for row in rows() {
            let stencil = stencil(row).unwrap_or_else(|e| panic!("{row:?}: {e}"));
            let (successors, values) = edges_and_holes(stencil);
            match row {
                CallRow::Helper { packed, .. } => {
                    assert_helper_contract(packed, &successors, &values);
                }
                CallRow::Here => {
                    assert_eq!(successors, [EXIT]);
                    assert!(values.is_empty());
                }
                CallRow::Direct { .. } => assert_direct_contract(&successors, &values),
                CallRow::Reload(_) => {
                    assert!(successors.iter().all(|s| *s == NEXT), "{successors:?}");
                    assert!(values.contains(&0), "the slot offset is hole 0");
                }
            }
        }
        assert!(crate::rustc::stencil(LEAVE_STATUS).is_some());
    }

    #[cfg(all(target_arch = "aarch64", target_vendor = "apple"))]
    #[test]
    fn helper_symbol_never_replaces_the_taken_edge() {
        for packed in [false, true] {
            let stencil = stencil(CallRow::helper(packed, true)).unwrap();
            let (edges, holes) = edges_and_holes(stencil);
            assert_helper_contract(packed, &edges, &holes);
            let row = crate::Row {
                stencil,
                hole: &[0; crate::HOLES],
                taken: None,
                cold: false,
            };
            let fields =
                crate::symbolic_fields(&[row], |_, index| index == HelperHole::Helper as u32);
            assert_eq!(fields.len(), 1);
            assert_eq!(fields[0].class, crate::BRANCH26);
            assert!(
                stencil
                    .relocs
                    .iter()
                    .any(|r| r.class == crate::class::CALL26
                        && r.offset as usize == fields[0].offset)
            );
        }
    }

    #[test]
    fn rows_beyond_the_contract_do_not_exist() {
        assert!(
            CallRow::Direct {
                argc: MAX_DIRECT_ARGC as u8 + 1,
                this: ThisRow::Strict,
                checked: true,
                pinned: true
            }
            .name()
            .is_err()
        );
        assert!(CallRow::Reload(Place::Mem).name().is_err());
    }
}
