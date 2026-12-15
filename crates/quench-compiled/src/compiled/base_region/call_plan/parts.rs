//! The stencil parts of a call chain: a pinned register's spill and reload, the helper row, and the
//! slot a register's row writes.

use super::*;

#[quench_macros::test_visible]
pub(in crate::compiled::base_region) fn slot(register: Register) -> u64 {
    u64::from(register.raw()) * SLOT
}

#[quench_macros::test_visible]
pub(super) fn part(stencil: &'static Stencil, holes: [u64; HOLES], exits: Vec<HoleKind>) -> CallPart {
    CallPart {
        stencil,
        holes,
        taken: None,
        exits,
        symbols: NO_SYMBOLS,
    }
}

pub fn spill_part(place: Place, register: Register) -> Result<CallPart, Refusal> {
    let row = numeric::Row {
        kind: Kind::Spill,
        dst: Place::Mem,
        a: place,
        b: Place::Mem,
        speculate: false,
    };
    Ok(part(
        numeric::stencil(row).map_err(|_| Refusal::Unlowered(None))?,
        padded_holes([slot(register)]),
        Vec::new(),
    ))
}

pub fn reload_part(place: Place, register: Register) -> Result<CallPart, Refusal> {
    Ok(part(
        call::stencil(CallRow::Reload(place)).map_err(|_| Refusal::Unlowered(None))?,
        padded_holes([slot(register)]),
        Vec::new(),
    ))
}

#[quench_macros::test_visible]
pub(super) fn helper_part(
    call_pc: u32,
    helper: HelperPlace,
    packed: Option<[u64; 2]>,
) -> Result<CallPart, Refusal> {
    let (address, symbols) = match helper {
        HelperPlace::Address(0) => return Err(Refusal::NoHelper),
        HelperPlace::Address(address) => (address as u64, NO_SYMBOLS),
        HelperPlace::Symbol(helper) => (
            0,
            [
                Some((HelperHole::Helper as u8, Symbol::Helper(helper as u32))),
                None,
            ],
        ),
    };
    let exits = vec![HoleKind::At(call_pc), HoleKind::Status];
    let mut holes = [0; HOLES];
    holes[HelperHole::CallPc as usize] = u64::from(call_pc);
    holes[HelperHole::Helper as usize] = address;
    let kind = CallRow::helper(packed.is_some(), matches!(helper, HelperPlace::Symbol(_)));
    if let Some([first, imm]) = packed {
        holes[HelperHole::PackedFirst as usize] = first;
        holes[HelperHole::PackedImm as usize] = imm;
    }
    let row = part(call::stencil(kind).map_err(|_| Refusal::Unlowered(None))?, holes, exits);
    Ok(CallPart { symbols, ..row })
}
