use super::*;
use numeric::library::{ADD, AND, MUL, PIN, SUB};
use quench_bjit::padded_holes;

fn register(web: Register) -> Option<Source> {
    Some(Source::Register(web))
}

fn shape(pattern: &str) -> Shape {
    supernodes::parse(pattern, supernodes::FAMILIES).expect(pattern)
}

/// `d = b * c`, then `e = a + d` with the product in the given operand.
fn mul_then_add(product_in: Operand) -> Vec<Decoded> {
    let (x, y) = if product_in == Operand::B {
        (register(3), register(5))
    } else {
        (register(5), register(3))
    };
    vec![
        Decoded::number(Kind::Mul, Some(5), register(1), register(2), None),
        Decoded::number(Kind::Add, Some(6), x, y, None),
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
    match_at(
        &shape(pattern),
        rows,
        at,
        &Block {
            targets: &targets,
            dead_after: &dead,
        },
    )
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
    rows[1] = Decoded::number(Kind::Add, Some(6), register(3), register(4), None);
    assert_eq!(
        matched(MUL_ADD, &rows, 0, &[], &[]),
        None,
        "the sum does not read the product"
    );
    rows[1] = Decoded::number(Kind::Add, Some(6), register(5), register(5), None);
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
        register(8),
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
        Decoded::number(Kind::Mul, Some(5), register(1), register(2), Some(4)),
        mul_then_add(Operand::B).remove(1),
    ];
    assert_eq!(matched(MUL_ADD, &rows, 0, &[], &[]), None);
}

#[test]
fn an_element_read_or_an_add_feeds_a_compare_and_branch() {
    let index = Decoded::heap(Heap::Index, Some(5), register(1), register(2));
    let compare = Decoded::number(Kind::Lt, None, register(3), register(5), Some(9));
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
    let sum = Decoded::number(Kind::Add, Some(5), register(1), register(2), None);
    let compare = Decoded::number(Kind::Lt, None, register(5), register(3), Some(9));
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
fn the_largest_supernode_comes_first() {
    let sizes: Vec<usize> = candidates()
        .iter()
        .map(|candidate| candidate.shape.keys.len())
        .collect();
    assert_eq!(candidates().len(), supernodes::SUPERNODES.len());
    assert!(sizes.windows(2).all(|pair| pair[0] >= pair[1]));
}

#[test]
fn only_a_commutative_row_exchanges_its_operands_to_meet_the_feeds() {
    let add = Node::Number((ADD, PIN, PIN + 1, PIN + 2, true));
    let sub = Node::Number((SUB, PIN, PIN + 1, PIN + 2, true));
    assert_eq!(oriented(add, Operand::B, &[Operand::B]), Some((add, false)));
    assert_eq!(
        oriented(add, Operand::A, &[Operand::B]),
        Some((Node::Number((ADD, PIN, PIN + 2, PIN + 1, true)), true))
    );
    assert_eq!(oriented(sub, Operand::A, &[Operand::B]), None);
    assert_eq!(
        oriented(sub, Operand::A, &[Operand::A, Operand::B]),
        Some((sub, false))
    );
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

#[cfg(target_arch = "x86_64")]
#[test]
fn a_tile_is_one_stencil_that_exits_at_its_first_pc_with_the_rows_own_holes() {
    let (between, a, c, d) = (PIN, PIN + 1, PIN + 2, PIN + 3);
    let first = planned(
        Node::Number((MUL, between, a, numeric::library::IMM, true)),
        padded_holes([10, 11, 12]),
        Some(40),
        None,
    );
    let second = planned(
        Node::Number((ADD, d, c, between, true)),
        padded_holes([20, 21, 22]),
        Some(41),
        None,
    );
    let supernode = &supernodes::SUPERNODES[0];
    let tile = fuse(40, &first, &second, Operand::B, supernode)
        .expect("a stencil for MUL then ADD over pins");
    assert!(tile.node.is_none() && tile.exits == [Exit::Spilling(40)] && tile.branch.is_none());
    assert_eq!(
        &tile.holes[..3],
        &[20, 21, 12],
        "role 2 is the first row's immediate; the others are the second row's"
    );
}

#[test]
fn the_hole_of_an_exchanged_operand_goes_with_it() {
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
    assert_eq!(joined(&first, &second, true, 0)[..3], [20, 22, 21]);
    assert_eq!(joined(&first, &second, false, 1 << 2)[..3], [20, 21, 12]);
}
