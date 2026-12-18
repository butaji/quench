use super::*;
use crate::staged::Concrete;

fn cell(
    registers: u64,
    room: u64,
    params: u64,
    entry: u64,
) -> EntryCellLayoutWords {
    let facts = registers | room << ROOM_SHIFT | params << PARAMS_SHIFT | entry << ENTRY_SHIFT;
    EntryCellLayoutWords {
        entry: 1,
        body: 0,
        facts,
        recovery: 0,
        counters: 0,
        scalar: 0,
        rows: 0,
        proven: 0,
        numbers: 0,
        uses_this: 0,
        invalidation: 0,
    }
}

/// Each word sits at the offset the layout names, in two 64-byte lines, and the layout's words are
/// the order the contract lists.
#[test]
fn the_entry_cell_is_one_line_with_the_contract_offsets() {
    let offsets = [
        ENTRY_CELL.entry_offset,
        ENTRY_CELL.body_offset,
        ENTRY_CELL.facts_offset,
        ENTRY_CELL.recovery_offset,
        ENTRY_CELL.counters_offset,
        ENTRY_CELL.scalar_offset,
        ENTRY_CELL.rows_offset,
        ENTRY_CELL.proven_offset,
        ENTRY_CELL.numbers_offset,
        ENTRY_CELL.uses_this_offset,
        ENTRY_CELL.invalidation_offset,
    ];
    assert_eq!(offsets, [0, 8, 16, 24, 32, 40, 48, 56, 64, 72, 80]);
    assert_eq!(
        (
            std::mem::size_of::<EntryCellLayoutWords>(),
            std::mem::align_of::<EntryCellLayoutWords>()
        ),
        (128, 64)
    );
}

#[test]
fn a_native_admission_is_the_room_rule() {
    let mut stage = Concrete::new();
    // The values stack holds `free` words past its top, with nothing reserved past the room and
    // the activations the call's own frame needs admitted.
    let mut admit = |cell: EntryCellLayoutWords, free: u64| {
        admit_native(
            &mut stage,
            std::ptr::addr_of!(cell) as u64,
            NativeStack {
                values: free,
                activations: u64::MAX,
                reserved: 0,
                need_activations: 1,
            },
            (),
        )
        .map(|(room, _)| room)
    };
    assert_eq!(
        admit(cell(5, 8, 2, 1), 100),
        Some(8),
        "kind and argc are not read"
    );
    assert_eq!(admit(cell(5, 8, 2, 0), 7), None);
}
