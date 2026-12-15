use crate::compiled::base_region::tile::joined;
use quench_bjit::numeric;
use crate::compiled_ext_traits::*;
use cranelift_codegen::ir::{self, types};
use quench_emit::{Builder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use crate::compiled::base_region::function::skipped;
use crate::compiled::base_region::*;
use quench_bjit::HOLES;
use quench_bjit::numeric::supernodes::{self, Key, NODES, Node, Operand, Supernode};
use quench_runtime::bitset::BitSet;
use crate::compiled::LaneHelpers;
use crate::compiled::base_rows::{self, Heap, HeapRow};
use crate::compiled::lane_unit::{InlinedCall, Origin};
use crate::compiled::osr_loop::LoopRegion;
use crate::compiled::{ElementViews, NativeFieldLoad};
use crate::compiled::lane_interface::OperandKinds;
use crate::compiled_ext_traits::*;
use oxc_ast::ast::{BinaryOperator, UnaryOperator};
use quench_bjit::numeric::{Kind, Place};
use quench_bjit::{PINNED, PINNED_F, Row as Placed, Stencil};
use quench_runtime::bytecode::{
    Atom, FieldBase, FieldLookup, OperandKind, Register, ResidualProgram, WideInstruction,
};
use quench_runtime::code_dependencies::InstanceofFact;
use quench_runtime::typed_ir::{Representation, Type};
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

use crate::compiled::base_region::tile::*;
use numeric::library::{ADD, AND, MUL, PIN, SUB};
use quench_bjit::padded_holes;

fn register(web: Register) -> Option<Source> {
    Some(Source::Register(web))
}

/// `d = b * c`, then `e = a + d` with the product in the given operand.
fn mul_then_add(product_in: Operand) -> Vec<Decoded> {
    let (x, y) = if product_in == Operand::B {
        (register(Register::from_raw(3)), register(Register::from_raw(5)))
    } else {
        (register(Register::from_raw(5)), register(Register::from_raw(3)))
    };
    vec![
        Decoded::number(Kind::Mul, Some(Register::from_raw(5)), register(Register::from_raw(1)), register(Register::from_raw(2)), None),
        Decoded::number(Kind::Add, Some(Register::from_raw(6)), x, y, None),
    ]
}

const MUL_ADD: &str = "NumericMultiply(*) ; NumericAdd(+) [0>1]";

fn matched(
    pattern: &str,
    rows: &[Decoded],
    at: usize,
    targets: &[usize],
    live_after: &[(usize, Register)],
) -> Option<Operand> {
    let mut set = BitSet::new(rows.len());
    targets.iter().for_each(|&row| {
        set.insert_growing(row);
    });
    let targets = set;
    let dead = |row: usize, web: Register| !live_after.contains(&(row, web));
    let (indices, fed) = match_at(
        rows,
        at,
        &Block {
            targets: &targets,
            dead_after: &dead,
        },
    )?;
    indices
        .iter()
        .any(|&i| supernodes::SUPERNODES[i].pattern == pattern)
        .then_some(fed)
}

#[test]
fn a_multiply_feeding_an_add_matches_and_names_the_fed_operand() {
    assert_eq!(
        matched(MUL_ADD, &mul_then_add(Operand::B), 0, &[], &[]),
        Some(Operand::B)
    );
    assert_eq!(
        matched(MUL_ADD, &mul_then_add(Operand::A), 0, &[], &[]),
        Some(Operand::A)
    );
}

#[test]
fn the_kinds_and_the_dataflow_edge_must_agree() {
    let mut rows = mul_then_add(Operand::B);
    assert_eq!(
        matched("NumericAdd(+) ; NumericAdd(+) [0>1]", &rows, 0, &[], &[]),
        None
    );
    assert_eq!(
        matched("NumericMultiply(*) ; Binary(-) [0>1]", &rows, 0, &[], &[]),
        None
    );
    rows[1] = Decoded::number(Kind::Add, Some(Register::from_raw(6)), register(Register::from_raw(3)), register(Register::from_raw(4)), None);
    assert_eq!(
        matched(MUL_ADD, &rows, 0, &[], &[]),
        None,
        "the sum does not read the product"
    );
    rows[1] = Decoded::number(Kind::Add, Some(Register::from_raw(6)), register(Register::from_raw(5)), register(Register::from_raw(5)), None);
    assert_eq!(
        matched(MUL_ADD, &rows, 0, &[], &[]),
        None,
        "the product is read twice"
    );
}

#[test]
fn the_first_value_must_be_dead_after_the_last_row() {
    let rows = mul_then_add(Operand::B);
    assert_eq!(matched(MUL_ADD, &rows, 0, &[], &[(1, 5)]), None);
    assert_eq!(
        matched(MUL_ADD, &rows, 0, &[], &[(1, 6), (0, 5)]),
        Some(Operand::B),
        "other webs and other rows do not count"
    );
}

#[test]
fn a_value_live_at_a_successor_is_not_dead() {
    let live = |pc: u32| if pc == 7 { vec![5] } else { vec![6] };
    assert!(live_nowhere(5, [8], live));
    assert!(!live_nowhere(5, [8, 7], live), "live at the branch target");
    assert!(live_nowhere(5, [], live));
}

#[test]
fn no_branch_may_enter_a_tile_past_its_first_row() {
    let rows = mul_then_add(Operand::B);
    assert_eq!(matched(MUL_ADD, &rows, 0, &[1], &[]), None);
    assert_eq!(
        matched(MUL_ADD, &rows, 0, &[0], &[]),
        Some(Operand::B),
        "entering at the first row is the tile's entry"
    );
}

#[test]
fn a_tile_starts_anywhere_in_the_block_and_stays_inside_it() {
    let mut rows = vec![Decoded::number(
        Kind::Move,
        Some(9),
        register(Register::from_raw(8)),
        None,
        None,
    )];
    rows.extend(mul_then_add(Operand::B));
    assert_eq!(matched(MUL_ADD, &rows, 0, &[], &[]), None);
    assert_eq!(matched(MUL_ADD, &rows, 1, &[], &[]), Some(Operand::B));
    assert_eq!(
        matched(MUL_ADD, &rows, 2, &[], &[]),
        None,
        "the window runs past the block"
    );
}

#[test]
fn a_branching_first_row_is_no_tile() {
    let rows = vec![
        Decoded::number(Kind::Mul, Some(Register::from_raw(5)), register(Register::from_raw(1)), register(Register::from_raw(2)), Some(4)),
        mul_then_add(Operand::B).remove(1),
    ];
    assert_eq!(matched(MUL_ADD, &rows, 0, &[], &[]), None);
}

#[test]
fn an_element_read_or_an_add_feeds_a_compare_and_branch() {
    let index = Decoded::heap(Heap::Index, Some(Register::from_raw(5)), register(Register::from_raw(1)), register(Register::from_raw(2)));
    let compare = Decoded::number(Kind::Lt, None, register(Register::from_raw(3)), register(Register::from_raw(5)), Some(9));
    assert_eq!(
        matched(
            "GetIndex ; JumpBinaryFalse(<) [0>1]",
            &[index, compare],
            0,
            &[],
            &[]
        ),
        Some(Operand::B)
    );
    let sum = Decoded::number(Kind::Add, Some(Register::from_raw(5)), register(Register::from_raw(1)), register(Register::from_raw(2)), None);
    let compare = Decoded::number(Kind::Lt, None, register(Register::from_raw(5)), register(Register::from_raw(3)), Some(9));
    assert_eq!(
        matched(
            "NumericAdd(+) ; JumpBinaryFalse(<) [0>1]",
            &[sum, compare],
            0,
            &[],
            &[]
        ),
        Some(Operand::A)
    );
}

#[test]
fn unlisted_pairs_skip_liveness() {
    let mut rows = mul_then_add(Operand::B);
    rows[0] = Decoded::number(Kind::Sub, Some(Register::from_raw(5)), register(Register::from_raw(1)), register(Register::from_raw(2)), None);
    let facts = Block {
        targets: &BitSet::new(rows.len()),
        dead_after: &|_, _| panic!("unlisted pair queried liveness"),
    };
    assert_eq!(match_at(&rows, 0, &facts), None);
}

#[test]
fn a_commutative_row_meets_the_feeds_with_either_operand_fed() {
    let add = Node::Number((ADD, PIN, PIN + 1, PIN + 2, true));
    let sub = Node::Number((SUB, PIN, PIN + 1, PIN + 2, true));
    assert!(meets_feeds(add, Operand::B, &[Operand::B]));
    assert!(meets_feeds(add, Operand::A, &[Operand::B]));
    assert!(!meets_feeds(sub, Operand::A, &[Operand::B]));
    assert!(meets_feeds(sub, Operand::A, &[Operand::A, Operand::B]));
}

fn planned(node: Node, holes: [u64; HOLES], exit: Option<u32>, target: Option<u32>) -> Planned {
    Planned {
        node: Some(node),
        ..Planned::single(skipped_stencil(), holes, target, exit)
    }
}

fn skipped_stencil() -> &'static Stencil {
    skipped().stencil
}

/// A planned number row as `plan::numbers` makes it: the library's canonical row, its operand holes
/// (given in the instruction's operand order) exchanged where the canonical row exchanged its operands.
fn planned_number(code: numeric::library::Code, [dst, a, b]: [u64; 3], exit: u32) -> Planned {
    let node = numeric::library::canonical(code);
    let holes = if node.2 == code.2 {
        [dst, a, b]
    } else {
        [dst, b, a]
    };
    planned(Node::Number(node), padded_holes(holes), Some(exit), None)
}

#[cfg(target_arch = "x86_64")]
#[test]
fn a_tile_is_one_stencil_that_exits_at_its_first_pc_with_the_rows_own_holes() {
    let (between, a, c, d) = (PIN, PIN + 1, PIN + 2, PIN + 3);
    let imm = numeric::library::IMM;
    // `between = a * imm`, then `d = c + between`: both canonical rows put the lower place first.
    let first = planned_number((MUL, between, a, imm, true), [10, 11, 12], 40);
    let second = planned_number((ADD, d, c, between, true), [20, 21, 22], 41);
    assert!(matches!(first.node, Some(Node::Number((MUL, _, x, _, _))) if x == imm));
    assert!(matches!(second.node, Some(Node::Number((ADD, _, x, _, _))) if x == between));
    let supernode = &supernodes::SUPERNODES[0];
    for fed in [Operand::A, Operand::B] {
        let tile = fuse(40, &first, &second, fed, supernode)
            .expect("a stencil for MUL then ADD over pins");
        assert!(tile.node.is_none() && tile.exits == [Exit::Spilling(40)] && tile.branch.is_none());
        assert_eq!(
            &tile.holes[..3],
            &[20, 12, 21],
            "role 1 is the first row's immediate; the others are the second row's, `c`'s hole kept"
        );
    }
}

#[test]
fn each_role_takes_the_first_rows_hole_where_it_reads_through_it() {
    let first = planned(
        Node::Number((MUL, PIN, PIN + 1, PIN + 2, true)),
        padded_holes([10, 11, 12]),
        Some(40),
        None,
    );
    let second = planned(
        Node::Number((AND, PIN + 3, PIN, numeric::library::IMM, true)),
        padded_holes([20, 21, 22]),
        Some(41),
        None,
    );
    assert_eq!(joined(&first, &second, 0)[..3], [20, 21, 22]);
    assert_eq!(joined(&first, &second, 1 << 2)[..3], [20, 21, 12]);
}
