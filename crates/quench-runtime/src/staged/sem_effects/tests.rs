use super::*;
use crate::staged::Stage;
use crate::staged::region::Region;

#[test]
fn a_load_and_a_store_name_their_regions() {
    let effects = effects_of(|stage| {
        let load_base = stage.constant(0);
        let value = stage.load_u32(Region::Frame.mutable(), load_base, 0);
        let store_base = stage.constant(0);
        stage.store_u32(Region::ObjectSlots.mutable(), store_base, 0, value);
    });
    assert_eq!(
        effects,
        reads(Region::Frame).union(writes(Region::ObjectSlots))
    );
}

#[test]
fn a_guest_call_may_run_guest_code() {
    assert!(effects_of(|stage| stage.call(CallKind::Guest)).contains(Effects::CALLS_JS));
    assert!(!effects_of(|stage| stage.call(CallKind::Helper)).contains(Effects::CALLS_JS));
}

#[test]
fn an_opcode_names_its_effects_by_its_row() {
    use crate::bytecode::Op;
    use crate::staged::op_summary::effects_of_op;
    assert!(effects_of_op(Op::GetField).contains(HEAP_READ));
    assert!(effects_of_op(Op::Call).contains(Effects::CALLS_JS));
    assert_eq!(effects_of_op(Op::WasmI32Add), Effects::PURE);
}
