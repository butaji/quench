use crate::compiled_ext_traits::*;
use quench_bjit::numeric;
use quench_emit::codegen::ir::{self, types};
use quench_emit::{Builder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use crate::compiled::base_region::*;
use quench_bjit::{HOLES, padded_holes};
use quench_runtime::staged::add_plan::Transition;
use quench_runtime::staged::naming::name_form;
use crate::compiled::LaneHelpers;
use crate::compiled::base_region::decode::*;
use crate::compiled::base_region::entry_facts::*;
use crate::compiled::base_region::function::inlined_exit_key;
use crate::compiled::base_region::globals::*;
use crate::compiled::base_region::link::SymbolSite;
use crate::compiled::base_region::link::row_entries;
use crate::compiled::base_region::link::*;
use crate::compiled::base_region::plan::*;
use crate::compiled::base_region::repr::*;
use crate::compiled::base_region::resume::ResumeTable;
use crate::compiled::base_region::resume::*;
use crate::compiled::base_region::sites::*;
use crate::compiled::base_region::span::*;
use crate::compiled::base_region::steps::covers;
use crate::compiled::base_region::steps::*;
use crate::compiled::base_region::stitch::*;
use crate::compiled::base_region::webs::*;
use crate::compiled::base_rows::{self, Heap, HeapRow};
use crate::compiled::lane_interface::OperandKinds;
use crate::compiled::lane_unit::{InlinedCall, Origin};
use crate::compiled::osr_loop::LoopRegion;
use crate::compiled::{ElementViews, NativeFieldLoad};
use crate::compiled_ext_traits::*;
use oxc_ast::ast::{BinaryOperator, UnaryOperator};
use quench_bjit::numeric::{Kind, Place};
use quench_bjit::{PINNED, PINNED_F, Row as Placed, Stencil};
use quench_runtime::bytecode::{
        Atom, FieldBase, FieldLookup, OperandKind, Register, ResidualProgram, WideInstruction,
    };
use quench_runtime::code_dependencies::InstanceofFact;
use quench_runtime::typed_ir::{Rep, Type};
use quench_runtime::value::Value;
use quench_runtime::vm::in_presence::InPresence;
use std::collections::BTreeMap;
use std::sync::Mutex;

use crate::compiled::base_region::names::*;
use numeric::site_bits::{NAME_FUNCTION_AT, site_edge};

/// The holes carry what `heap_rows::name_row` unpacks: shapes, the name word, the slot and the function offset.
#[test]
fn the_holes_pack_the_edge_the_row_unpacks() {
    let name = Name {
        transition: Transition {
            before: quench_edge::ShapeId::from_raw(5),
            after: quench_edge::ShapeId::from_raw(9),
            slot: 1,
            layouts: [5, 9].map(quench_edge::LayoutId::from_raw),
        },
        word: 0xABCD,
    };
    let [shapes, word, site, ..] = name.holes(24);
    assert_eq!(
        (site_edge(shapes, site), word, site >> NAME_FUNCTION_AT),
        ([5, 9, 1], 0xABCD, 24)
    );
}

/// The name slot is an inline-or-arena slot below the inline count and an arena run past it.
#[test]
fn the_form_follows_the_slot() {
    let heap = |slot| {
        Name {
            transition: Transition {
                before: quench_edge::ShapeId::from_raw(0),
                after: quench_edge::ShapeId::from_raw(1),
                slot,
                layouts: [0, 1].map(quench_edge::LayoutId::from_raw),
            },
            word: 0,
        }
        .heap()
    };
    assert_eq!(
        heap(0),
        Heap::Name {
            form: quench_runtime::staged::Form::Either
        }
    );
    assert_eq!(
        heap(u16::MAX),
        Heap::Name {
            form: quench_runtime::staged::Form::Arena
        }
    );
}
