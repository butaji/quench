use crate::compiled_ext_traits::*;
use cranelift_codegen::ir::{self, types};
use quench_emit::{Builder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use crate::compiled::base_region::*;
use crate::compiled::lane_interface::OperandKinds;
use quench_rows::Lattice;
use crate::compiled::lane_types::OperandClass;
use quench_runtime::typed_ir::{Representation, Type};
use crate::compiled::LaneHelpers;
use crate::compiled::base_rows::{self, Heap, HeapRow};
use crate::compiled::lane_unit::{InlinedCall, Origin};
use crate::compiled::osr_loop::LoopRegion;
use crate::compiled::{ElementViews, NativeFieldLoad};
use crate::compiled_ext_traits::*;
use oxc_ast::ast::{BinaryOperator, UnaryOperator};
use quench_bjit::numeric::{self, Kind, Place};
use quench_bjit::{PINNED, PINNED_F, Row as Placed, Stencil};
use quench_runtime::bytecode::{
    Atom, FieldBase, FieldLookup, OperandKind, Register, ResidualProgram, WideInstruction,
};
use quench_runtime::code_dependencies::InstanceofFact;
use quench_runtime::value::Value;
use quench_runtime::vm::in_presence::InPresence;
use std::collections::BTreeMap;
use std::sync::Mutex;
use crate::compiled::base_region::function::inlined_exit_key;
use crate::compiled::base_region::sites::*;
use crate::compiled::base_region::decode::*;
use crate::compiled::base_region::entry_facts::*;
use crate::compiled::base_region::globals::*;
use crate::compiled::base_region::link::SymbolSite;
use crate::compiled::base_region::link::row_entries;
use crate::compiled::base_region::link::*;
use crate::compiled::base_region::plan::*;
use crate::compiled::base_region::repr::*;
use crate::compiled::base_region::resume::ResumeTable;
use crate::compiled::base_region::resume::*;
use crate::compiled::base_region::span::*;
use crate::compiled::base_region::steps::covers;
use crate::compiled::base_region::steps::*;
use crate::compiled::base_region::stitch::*;
use crate::compiled::base_region::webs::*;

use crate::compiled::base_region::repr::*;

const INT: OperandKinds = OperandKinds::INT32;

fn variant(kind: Kind, kinds: OperandKinds) -> Variant {
    variant_of(kind, Some(&kinds))
}

#[test]
fn a_site_that_never_declined_takes_the_int32_row() {
    assert_eq!(variant(Kind::Add, OperandKinds::NONE), Variant::Int32);
    assert_eq!(variant(Kind::Add, INT), Variant::Int32);
    assert_eq!(variant_of(Kind::Add, None), Variant::Int32);
}

#[test]
fn a_number_site_takes_the_double_row() {
    assert_eq!(
        variant(Kind::Mul, INT.join(OperandKinds::DOUBLE)),
        Variant::Double
    );
    assert_eq!(
        variant(Kind::Add, INT.join(OperandKinds::WIDENED)),
        Variant::Double
    );
}

#[test]
fn a_string_on_add_takes_the_concatenation_row() {
    assert_eq!(variant(Kind::Add, OperandKinds::STRING), Variant::Concat);
    assert_eq!(
        variant(Kind::Add, INT.join(OperandKinds::STRING)),
        Variant::Concat
    );
}

#[test]
fn other_kinds_take_the_generic_row() {
    assert_eq!(variant(Kind::Sub, OperandKinds::STRING), Variant::Generic);
    assert_eq!(variant(Kind::Add, OperandKinds::OTHER), Variant::Generic);
    assert_eq!(variant(Kind::Lt, OperandKinds::BIGINT), Variant::Generic);
}

/// A site read into a pinned double keeps its Number proof (the dependency the code holds and the row that drops
/// the tag test); an object read into a frame slot keeps its object proof; a read into the other place, a read with
/// no inline-cache row keeps none; a helper step keeps its proof, as the body tests the word after it.
#[test]
fn a_typed_read_keeps_its_proof_only_where_a_check_drops() {
    let (number, object) = typed_dependency_pair();
    let read = |dst: Register, typed: quench_runtime::code_dependencies::SlotDependency| Decoded {
        ic: Some(7),
        proven: true,
        typed: Some(typed),
        ..Decoded::heap(Heap::Site, Some(dst), Some(Source::Register(2)), None)
    };
    // Web 0 holds a pinned double, web 1 a frame slot; web 2 is the receiver.
    let homes = Homes::of(
        &[],
        &[0],
        vec![0, 1, 2],
        &[Vec::new(), Vec::new(), Vec::new()],
    );
    let mut rows = [
        read(0, number),
        read(1, number),
        read(1, object),
        Decoded {
            ic: None,
            ..read(0, number)
        },
    ];
    keep_typed_reads(&homes, &mut rows);
    assert_typed_rows(&rows);
    let mut calling = [Decoded::step(Step::Helper, None), read(0, number)];
    keep_typed_reads(&homes, &mut calling);
    assert!(
        calling[1].typed.is_some(),
        "a read after a helper step keeps its proof: the body tests its invalidation word before the read"
    );
}

fn assert_typed_rows(rows: &[Decoded]) {
    assert_eq!(
        rows.iter()
            .map(|row| row.typed.is_some())
            .collect::<Vec<_>>(),
        [true, false, true, false]
    );
}

#[test]
fn only_the_int32_row_speculates() {
    assert!(Variant::Int32.speculates());
    assert!(
        ![Variant::Double, Variant::Concat, Variant::Generic]
            .iter()
            .any(|variant| variant.speculates())
    );
}

fn typed_dependency_pair() -> (
    quench_runtime::code_dependencies::SlotDependency,
    quench_runtime::code_dependencies::SlotDependency,
) {
    let number = quench_runtime::code_dependencies::SlotDependency {
        shape: 7,
        slot: 2,
        ty: Type::NUMBER,
        layout: None,
    };
    let object = quench_runtime::code_dependencies::SlotDependency {
        shape: 7,
        slot: 2,
        ty: Type::DIRECT_OBJECT_FAMILY,
        layout: None,
    };
    (number, object)
}

#[test]
fn a_receiver_guard_requires_the_original_word_after_the_read() {
    use crate::compiled::base_region::proofs::surviving_receiver;

    let mut read = site_read_row(4, 0, 5);
    assert_eq!(surviving_receiver(&read), None);
    read.ic = Some(7);
    assert_eq!(surviving_receiver(&read), Some(Register::from_raw(4)));
    read.also = Some(Register::from_raw(4));
    assert_eq!(surviving_receiver(&read), None);
    read.also = None;
    read.completes = true;
    assert_eq!(surviving_receiver(&read), None);
    read.completes = false;
    read.dst = Some(Register::from_raw(4));
    assert_eq!(surviving_receiver(&read), None);

    let mut store = site_store_row(Register::from_raw(4), 0, Atom::from_raw(0), Register::from_raw(5));
    store.ic = Some(7);
    assert_eq!(surviving_receiver(&store), Some(Register::from_raw(4)));
}
