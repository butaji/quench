//! Order each block so a two-address result can take the register of an operand that dies
//! there. A pure value moves down to just after the last other use of its operands (never
//! past its own first use), so the old value of a loop counter dies where its step is
//! computed; and a commutative operation puts first the operand that dies there, the later
//! defined one where both do. Neither changes a value or an effect.
use crate::inst_predicates::is_pure_for_egraph;
use crate::ir::{Block, Function, Inst, InstructionData, Opcode, Value, ValueDef};
use alloc::vec::Vec;
use core::cmp::Ordering;
use cranelift_entity::SecondaryMap;
use smallvec::SmallVec;

/// The users of every value: the instructions whose arguments (block arguments included) name it.
type Users = SecondaryMap<Value, SmallVec<[Inst; 4]>>;

pub(crate) fn run(func: &mut Function) {
    let mut users = Users::new();
    for block in func.layout.blocks() {
        for inst in func.layout.block_insts(block) {
            for value in func.dfg.inst_values(inst) {
                users[func.dfg.resolve_aliases(value)].push(inst);
            }
        }
    }
    let blocks: Vec<Block> = func.layout.blocks().collect();
    for block in blocks {
        sink(func, &users, block);
        order_commutative(func, &users, block);
    }
}

/// Whether `inst` narrows its operand to a lower word, which reads the operand's register.
fn is_narrowing(func: &Function, inst: Inst) -> bool {
    matches!(func.dfg.insts[inst], InstructionData::Unary { opcode: Opcode::Ireduce, .. })
}

/// The last user of `value` other than `inst`, where every user is in `block`, a narrowing's
/// users standing for the narrowing; `None` where the value lives past the block or has no
/// other user.
fn last_other_use(func: &Function, users: &Users, block: Block, value: Value, inst: Inst) -> Option<Inst> {
    let mut last = None;
    for &user in &users[value] {
        if func.layout.inst_block(user) != Some(block) {
            return None;
        }
        let reader = match is_narrowing(func, user) {
            true => last_other_use(func, users, block, func.dfg.first_result(user), inst),
            false => Some(user),
        };
        if let Some(reader) = reader.filter(|reader| *reader != inst)
            && last.is_none_or(|known| func.layout.pp_cmp(reader, known) == Ordering::Greater) {
            last = Some(reader);
        }
    }
    last
}

/// The first user of `value` in `block`, or its terminator where every user is elsewhere.
fn first_use(func: &Function, users: &Users, block: Block, value: Value) -> Option<Inst> {
    users[value].iter().copied().filter(|user| func.layout.inst_block(*user) == Some(block))
        .min_by(|a, b| func.layout.pp_cmp(*a, *b))
        .or_else(|| func.layout.last_inst(block))
}

/// Moves each pure value of `block` to just after its operands' last other use, last first so
/// a value moves after the values it feeds have.
fn sink(func: &mut Function, users: &Users, block: Block) {
    let insts: Vec<Inst> = func.layout.block_insts(block).collect();
    for &inst in insts.iter().rev() {
        if !is_pure_for_egraph(func, inst) || func.dfg.inst_args(inst).is_empty() {
            continue;
        }
        let result = func.dfg.first_result(inst);
        // Only a value the block passes on (a loop's next counter) gains: it can then take
        // the register its old value leaves.
        if !users[result].iter().any(|user| func.dfg.insts[*user].opcode().is_branch()) {
            continue;
        }
        let args: SmallVec<[Value; 4]> = func.dfg.inst_values(inst).map(|value| func.dfg.resolve_aliases(value)).collect();
        let Some(last) = args.iter().filter_map(|&arg| last_other_use(func, users, block, arg, inst))
            .max_by(|a, b| func.layout.pp_cmp(*a, *b)) else { continue };
        let Some(first) = first_use(func, users, block, result) else { continue };
        if func.layout.pp_cmp(last, inst) == Ordering::Less || func.layout.pp_cmp(last, first) != Ordering::Less {
            continue;
        }
        let Some(before) = func.layout.next_inst(last) else { continue };
        func.layout.remove_inst(inst);
        func.layout.insert_inst(inst, before);
    }
}

/// Whether `value`'s register is free after `inst`: every user is in `block` and `inst` is
/// the last, and a narrowing's operand is free there too.
fn dies_at(func: &Function, users: &Users, block: Block, value: Value, inst: Inst) -> bool {
    let narrowed = match func.dfg.value_def(value) {
        ValueDef::Result(def, _) if is_narrowing(func, def) => Some(func.dfg.resolve_aliases(func.dfg.inst_args(def)[0])),
        _ => None,
    };
    users[value].iter().all(|&user| func.layout.inst_block(user) != Some(block)
        || func.layout.pp_cmp(user, inst) != Ordering::Greater)
        && !lives_past(func, users, block, value)
        && narrowed.is_none_or(|source| last_other_use(func, users, block, source, inst)
            .is_some_and(|last| func.layout.pp_cmp(last, inst) != Ordering::Greater))
}

/// Whether `value` is live out of `block`: a block reachable from it reads the value before
/// any path redefines it (reaches the value's defining block again).
fn lives_past(func: &Function, users: &Users, block: Block, value: Value) -> bool {
    let home = match func.dfg.value_def(value) {
        ValueDef::Result(inst, _) => func.layout.inst_block(inst),
        ValueDef::Param(param_block, _) => Some(param_block),
        _ => None,
    };
    let mut seen: SecondaryMap<Block, bool> = SecondaryMap::new();
    let mut stack: Vec<Block> = successors(func, block).collect();
    while let Some(next) = stack.pop() {
        if core::mem::replace(&mut seen[next], true) || Some(next) == home {
            continue;
        }
        if users[value].iter().any(|user| func.layout.inst_block(*user) == Some(next)) {
            return true;
        }
        stack.extend(successors(func, next));
    }
    false
}

/// The blocks `block`'s terminator may go to.
fn successors(func: &Function, block: Block) -> impl Iterator<Item = Block> + '_ {
    let destinations = func.layout.last_inst(block).map_or(&[][..], |last| func.dfg.insts[last].branch_destination(&func.dfg.jump_tables, &func.dfg.exception_tables));
    destinations.iter().map(|call| call.block(&func.dfg.value_lists))
}

/// Where `value` is defined in `block`: its instruction, `None` for a value from before it.
fn defined_in(func: &Function, block: Block, value: Value) -> Option<Inst> {
    match func.dfg.value_def(value) {
        ValueDef::Result(inst, _) if func.layout.inst_block(inst) == Some(block) => Some(inst),
        _ => None,
    }
}

/// Puts first the operand of each commutative operation of `block` that dies there: where
/// both do, one from before the block (a loop-carried value) or else the later defined.
fn order_commutative(func: &mut Function, users: &Users, block: Block) {
    let insts: Vec<Inst> = func.layout.block_insts(block).collect();
    for inst in insts {
        let InstructionData::Binary { opcode: Opcode::Iadd | Opcode::Imul | Opcode::Band | Opcode::Bor | Opcode::Bxor, args } = func.dfg.insts[inst] else {
            continue;
        };
        let [left, right] = args.map(|value| func.dfg.resolve_aliases(value));
        let constant = |value| defined_in(func, block, value).is_some_and(|def| func.dfg.insts[def].opcode() == Opcode::Iconst);
        if left == right || constant(left) || constant(right) {
            continue;
        }
        let swap = match (dies_at(func, users, block, left, inst), dies_at(func, users, block, right, inst)) {
            (false, true) => true,
            (true, true) => match (defined_in(func, block, left), defined_in(func, block, right)) {
                (Some(_), None) => true,
                (Some(l), Some(r)) => func.layout.pp_cmp(r, l) == Ordering::Greater,
                _ => false,
            },
            _ => false,
        };
        if swap {
            func.dfg.inst_args_mut(inst).swap(0, 1);
        }
    }
}
