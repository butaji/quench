use super::*;

pub(super) fn assert_binding_call_is_stepped() {
    use quench_runtime::bytecode::Op;
    let binds_this = WideInstruction::new(
        Op::Call,
        1 | quench_runtime::bytecode::SET_THIS_REGISTER,
        2,
        3,
        0,
    );
    assert_eq!(
        CallForm::of(binds_this),
        binds_this
            .writes_current_this()
            .then_some(CallForm::Stepped),
        "a call that binds `this` is the helper step"
    );
}

pub(super) fn assert_stale_cells_decline() {
    let helper = |why| Choice::Helper(why);
    let unpublished = DirectFacts {
        facts: CellFacts {
            room: 9,
            ..facts(4, 2).facts
        },
        ..facts(4, 2)
    };
    assert_eq!(
        choose(&SHAPE, Some(&unpublished)),
        helper(Declined::Facts),
        "the cell describes another window"
    );
    let other_kind = DirectFacts {
        facts: CellFacts {
            entry: 1,
            ..facts(4, 2).facts
        },
        ..facts(4, 2)
    };
    assert_eq!(
        choose(&SHAPE, Some(&other_kind)),
        helper(Declined::Facts),
        "not a plain activation"
    );
}

pub(super) fn assert_helper_row(chain: &CallChain, helper_at: usize) {
    assert_eq!(
        chain.parts[helper_at].exits,
        [HoleKind::At(SHAPE.call_pc), HoleKind::Status]
    );
    assert_eq!(
        chain.parts[helper_at].holes[..2],
        [u64::from(SHAPE.call_pc), 0x4000]
    );
}

pub(super) fn statuses_match_the_protocol() {
    use crate::compiled as compiled;
    use quench_facts::call_record::LANE_BODY_NOT_ENTERED;
    assert_eq!(
        [
            compiled::LANE_CALL_COMPLETED,
            compiled::LANE_CALL_MISSED,
            compiled::LANE_CALL_LEFT,
            compiled::LANE_CALL_TERMINATED,
            compiled::LANE_CALL_BRANCHED,
            compiled::LaneExit::Callee.word()
        ],
        [
            protocol::LANE_CALL_COMPLETED,
            protocol::LANE_CALL_MISSED,
            protocol::LANE_CALL_LEFT,
            protocol::LANE_CALL_TERMINATED,
            protocol::LANE_CALL_BRANCHED,
            protocol::CALLEE_EXIT
        ]
    );
    assert_eq!(
        [
            compiled::RETURN_STATUS_BASE,
            compiled::LANE_BODY_RETURNED,
            LANE_BODY_NOT_ENTERED,
            compiled::NATIVE_JS_STOPPED,
            compiled::TERMINATED_STATUS as u32
        ],
        [
            protocol::GENERAL_RETURN_STATUS_BASE,
            protocol::LANE_BODY_RETURNED,
            protocol::LANE_BODY_NOT_ENTERED,
            protocol::NATIVE_JS_STOPPED,
            protocol::TERMINATED_STATUS
        ]
    );
}

pub(super) fn assert_method_form_needs_read(shape: CallShape, direct: &DirectFacts) {
    assert_eq!(
        choose(
            &CallShape {
                method: None,
                ..shape
            },
            Some(direct)
        ),
        Choice::Helper(Declined::Form),
        "a method form needs its read"
    );
}

pub(super) fn assert_method_chain_rows(chain: &CallChain) {
    assert_eq!(
        chain.parts[1].exits,
        vec![crate::compiled::base_region::plan::HoleKind::Ahead(2)],
        "a miss takes the helper row behind the direct row"
    );
    assert_eq!(
        chain.parts[2].taken,
        Some(4),
        "the direct row completes past the helper row"
    );
    assert_eq!(
        chain.records.first().map(|record| record.callee_register),
        Some(7),
        "the direct row checks the scratch register"
    );
}
