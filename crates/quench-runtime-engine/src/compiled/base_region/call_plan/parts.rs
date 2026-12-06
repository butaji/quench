//! The stencil parts of a call chain: a pinned register's spill and reload, the helper row, and the
//! slot a register's row writes.

use super::*;

pub(super) fn slot(register: Register) -> u64 {
    u64::from(register) * SLOT
}

pub(super) fn part(stencil: &'static Stencil, holes: [u64; HOLES], exits: Vec<Exit>) -> CallPart {
    CallPart {
        stencil,
        holes,
        taken: None,
        exits,
        symbols: NO_SYMBOLS,
    }
}

pub(crate) fn spill_part(place: Place, register: Register) -> Result<CallPart, String> {
    let row = numeric::Row {
        kind: Kind::Spill,
        dst: Place::Mem,
        a: place,
        b: Place::Mem,
        speculate: false,
    };
    Ok(part(
        numeric::stencil(row)?,
        padded_holes([slot(register)]),
        Vec::new(),
    ))
}

pub(crate) fn reload_part(place: Place, register: Register) -> Result<CallPart, String> {
    Ok(part(
        call::stencil(CallRow::Reload(place))?,
        padded_holes([slot(register)]),
        Vec::new(),
    ))
}

pub(super) fn helper_part(
    call_pc: u32,
    helper: HelperPlace,
    packed: Option<[u64; 2]>,
) -> Result<CallPart, String> {
    let (address, symbols) = match helper {
        HelperPlace::Address(0) => return Err("call: no helper address".to_string()),
        HelperPlace::Address(address) => (address as u64, NO_SYMBOLS),
        HelperPlace::Symbol(helper) => (
            0,
            [
                Some((HelperHole::Helper as u8, Symbol::Helper(helper as u32))),
                None,
            ],
        ),
    };
    let exits = vec![Exit::At(call_pc), Exit::Status];
    let mut holes = [0; HOLES];
    holes[HelperHole::CallPc as usize] = u64::from(call_pc);
    holes[HelperHole::Helper as usize] = address;
    let row = match packed {
        None => part(call::stencil(CallRow::Helper)?, holes, exits),
        Some([first, imm]) => {
            holes[HelperHole::PackedFirst as usize] = first;
            holes[HelperHole::PackedImm as usize] = imm;
            part(call::stencil(CallRow::HelperPacked)?, holes, exits)
        }
    };
    Ok(CallPart { symbols, ..row })
}
