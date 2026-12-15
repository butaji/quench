use crate::compiled_ext_traits::*;
use quench_emit::codegen::ir::{self, types};
use quench_emit::{Builder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use crate::compiled::entry_protocol::entry_call;
use crate::compiled::{LaneExit, LoopRegion};
use quench_facts::call_record::{CallOutcome, Word};
use quench_runtime::value::Value;
use quench_runtime::vm::engine_types::ExitKind;
use quench_runtime::vm::engine_types::ExitSite;
use quench_runtime::vm::engine_types::ExitTable;
use quench_runtime::vm::engine_types::{ExitFact, FactMissing};
use std::collections::HashMap;

use crate::compiled::exit_protocol::*;
use quench_facts::call_record::{LaneStatus, return_status, return_status_pc};

const EXITS: [LaneExit; 7] = [
    LaneExit::At(0),
    LaneExit::At(u32::MAX as usize),
    LaneExit::Inlined { frame: 0, pc: 0 },
    LaneExit::Inlined { frame: 3, pc: 9 },
    LaneExit::Inlined {
        frame: 1 << 20,
        pc: u32::MAX,
    },
    LaneExit::Callee,
    LaneExit::Entry,
];

#[test]
fn a_leave_word_decodes_to_its_leave() {
    for exit in EXITS {
        assert_eq!(LaneExit::decode(exit.word()), exit);
    }
    assert_eq!(LaneExit::At(7).word(), 7, "a caller PC is its own word");
}

#[test]
fn each_exit_kind_round_trips_and_names_its_own_word() {
    for kind in ExitKind::KINDS {
        assert_eq!(ExitKind::of(kind.word(ExitKind::PLACE_MASK)), kind);
        assert_eq!(ExitKind::of(kind.word(0)), kind);
    }
    let words: Vec<u64> = EXITS.iter().map(|exit| exit.word()).collect();
    assert!(
        words
            .iter()
            .enumerate()
            .all(|(at, word)| !words[..at].contains(word)),
        "each leave has its own word"
    );
}

#[test]
fn the_reader_separates_completion_leaves_and_termination() {
    let word = LaneExit::Inlined { frame: 1, pc: 2 }.word();
    assert_eq!(
        LaneExit::read(entry_call(0), LaneStatus::NativeJsStopped as u32, word, || unreachable!()),
        LaneExit::Inlined { frame: 1, pc: 2 }
    );
    assert_eq!(
        LaneExit::read(entry_call(0), LaneStatus::Terminated as u32, 0, || unreachable!()),
        LaneExit::Terminated
    );
    let returned = LaneExit::read(
        entry_call(0),
        LaneStatus::Returned as u32,
        Value::UNDEFINED.to_bits(),
        || 5,
    );
    assert!(matches!(returned, LaneExit::Returned { pc: 5, .. }));
}

#[test]
fn each_named_status_round_trips_and_no_return_status_is_named() {
    for status in LaneStatus::ALL {
        assert_eq!(LaneStatus::of(status as u32), Some(status));
        assert!(
            (status as u32) < return_status(0),
            "a named status is below every return status"
        );
    }
    assert_eq!(LaneStatus::of(return_status(0)), None);
    assert_eq!(LaneStatus::of(0), None);
}

/// The AOT completion's status decodes to the record it names, and only return statuses name one.
#[test]
fn an_aot_completion_reads_as_the_leave_at_its_record() {
    for pc in [0, 1, 2047] {
        assert_eq!(return_status_pc(return_status(pc)), Some(pc));
        assert_eq!(
            LaneExit::read(
                entry_call(0),
                return_status(pc),
                Value::UNDEFINED.to_bits(),
                || unreachable!()
            ),
            LaneExit::At(pc as usize)
        );
    }
    assert_eq!(return_status_pc(LaneStatus::Threw as u32), None);
}

/// Every producer of a leave word stops with `NATIVE_JS_STOPPED` (the stencil entry thunks
/// return it, `stencil_layout_matches`), which the one reader decodes.
#[test]
fn a_leave_status_decodes_its_word() {
    for exit in EXITS {
        assert_eq!(
            LaneExit::read(
                entry_call(0),
                LaneStatus::NativeJsStopped as u32,
                exit.word(),
                || unreachable!()
            ),
            exit
        );
    }
    assert_eq!(
        LaneExit::read(entry_call(0), 0, LaneExit::Entry.word(), || unreachable!()),
        LaneExit::At(0),
        "status 0 is no leave"
    );
}

#[test]
fn outcome_round_trips_every_variant() {
    let decode = CallOutcome::<Word>::decode;
    assert!(matches!(
        decode(LaneStatus::Terminated as u32, 0, || unreachable!()),
        CallOutcome::Terminated
    ));
    assert!(matches!(
        decode(LaneStatus::NotEntered as u32, 0, || unreachable!()),
        CallOutcome::NotEntered
    ));
    assert!(matches!(
        decode(LaneStatus::Returned as u32, 42, || 7),
        CallOutcome::Returned { pc: 7, value: 42 }
    ));
    assert!(matches!(
        decode(LaneStatus::Threw as u32, 0, || 11),
        CallOutcome::Threw { pc: 11 }
    ));
    let word = LaneExit::Callee.word();
    assert!(matches!(
        decode(LaneStatus::NativeJsStopped as u32, word, || unreachable!()),
        CallOutcome::Exit(stop) if stop == word
    ));
    assert!(matches!(
        decode(return_status(19), 0, || unreachable!()),
        CallOutcome::Frame(19)
    ));
}
