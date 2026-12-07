//! The rows are the authority on what an operation touches, and `Operation::effects` is their
//! summary: every region a row's loads and stores name (recorded by the `Trace` stage) is among
//! the regions the operation's effect row declares.

use quench_runtime::bytecode::{FieldBase, FieldLookup};
use quench_runtime::staged::ic::{IcOp, Reached, run};
use quench_runtime::staged::trace::Trace;
use quench_runtime::staged::{Operation, RegionSet, Stage};
use quench_runtime::typed_ir::Representation;

/// The regions of `measured` that `declared` lacks.
fn beyond(measured: RegionSet, declared: RegionSet) -> u16 {
    measured.0 & !declared.0
}

/// A field read's rows, own slot or prototype slot, read only regions its declared row names and store nothing.
#[test]
fn a_field_reads_rows_stay_within_its_declared_effects() {
    let declared = Operation::<u64, ()>::GetField {
        base: FieldBase(FieldBase::NESTED),
        lookup: FieldLookup::Site(0),
        destination: 0,
    }
    .effects();
    for ops in field_reads() {
        let mut trace = Trace::default();
        let (record, records) = (trace.constant(0), trace.constant(1));
        let at = Reached {
            record,
            ..Reached::bare(0)
        };
        let _ = run(&mut trace, &ops, at, Some(records), ());
        assert_eq!(
            beyond(trace.reads, declared.reads),
            0,
            "{ops:?} reads past its declared row: {:#06x} beyond {:#06x}",
            trace.reads.0,
            declared.reads.0
        );
        assert_eq!(trace.writes, RegionSet::NONE, "a read stores nothing");
    }
}

/// A field read's op lists: an own slot, and a prototype's slot past the receiver's shape.
fn field_reads() -> [Vec<IcOp<'static>>; 2] {
    let load = IcOp::LoadSlot {
        slot: 1,
        form: quench_runtime::staged::object::Form::Either,
        storage_len: 2,
        rep: Representation::Tagged,
    };
    [
        vec![IcOp::GuardShape(1), load],
        vec![
            IcOp::GuardShape(1),
            IcOp::Prototype,
            IcOp::GuardShape(2),
            IcOp::LoadPrototypeSlot(0),
        ],
    ]
}
