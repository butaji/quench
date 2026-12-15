use super::liveness::{RegisterSet, register_dead};
use crate::bytecode::{
    Body, Function, FunctionKind, Instr, NumericLocalStoreTarget, Op, Operand, REGISTER_MASK,
    Traits, specialized_numeric_op, the_op,
};

use super::rewrite::{
    LOCAL_READERS, NOP, NUMERIC_INDEX_CONSUMERS, NUMERIC_LOCAL_PRODUCERS, OpSet, next_live,
    protected_positions,
};

const LOCAL_BINDING_STORE_OP: Op = the_op(Traits::LOCAL_BINDING_STORE);
const PLAIN_LOCAL_STORE_OP: Op = the_op(Traits::PLAIN_LOCAL_STORE);
/// The instructions a window rule reads from a `pc`: the live ones, up to three.
const RULE_WINDOW_LEN: usize = 3;

type Rule = fn(&[Instr]) -> Option<NumericLocalStoreTarget>;

/// A pair whose first op is in `first` (a derived set, see `rewrite::OpSet`) and second is `second`.
struct CompactRule {
    first: &'static OpSet,
    second: Op,
    replacement: fn(Instr, Instr, RegisterSet) -> Option<Instr>,
}

/// A window whose ops are each in the matching derived set.
struct TripleCompactRule {
    pattern: [&'static OpSet; 3],
    replacement: fn(Instr, Instr, Instr, RegisterSet) -> Option<Instr>,
}

// The window rule `local_inc_store` stays a function: its ends must name the same local, and
// the `IncDec` update's `BooleanFlag` picks the direction. Both are dataflow, which no row states.
const RULES: &[Rule] = &[local_inc_store];
// `binary_local_target` needs the first op's row to admit a numeric local target. The store
// takes the binding-store role: `StoreEnvLocal` shares `StoreLocal`'s row fields but stores to an environment slot.
const NUMERIC_COMPACT_RULES: &[CompactRule] = &[CompactRule {
    first: &NUMERIC_LOCAL_PRODUCERS,
    second: LOCAL_BINDING_STORE_OP,
    replacement: binary_local_target,
}];
const PLAIN_LOCAL_COMPACT_RULES: &[CompactRule] = &[CompactRule {
    first: &NUMERIC_LOCAL_PRODUCERS,
    second: PLAIN_LOCAL_STORE_OP,
    replacement: binary_local_target,
}];
// `local_index_sources` reads two local operands into a `GetIndex`: both sources are local reads,
// and the index op's B and C are index operands.
const TRIPLE_COMPACT_RULES: &[TripleCompactRule] = &[TripleCompactRule {
    pattern: [&LOCAL_READERS, &LOCAL_READERS, &NUMERIC_INDEX_CONSUMERS],
    replacement: local_index_sources,
}];

pub(super) fn apply(function: &mut Function, live: Option<&[RegisterSet]>) {
    if let Some(live) = live {
        compact_binary_stores(function, live, NUMERIC_COMPACT_RULES, TRIPLE_COMPACT_RULES);
    }
    for pc in 0..function.code.len() {
        if function.code[pc].op() == NOP {
            continue;
        }
        // The rules read the live instructions from `pc`, the `Nop`s they fall through skipped.
        let window: smallvec::SmallVec<[Instr; RULE_WINDOW_LEN]> = function.code[pc..]
            .iter()
            .copied()
            .filter(|instruction| instruction.op() != NOP)
            .take(RULE_WINDOW_LEN)
            .collect();
        if let Some(target) = RULES.iter().find_map(|rule| rule(&window[..])) {
            function.code[pc].set_numeric_local_store_target(Some(target));
        }
    }
    for instruction in &mut function.code {
        if instruction.op().traits().has(Traits::BINARY_RESULT)
            && let Some(op) = specialized_numeric_op(instruction.binary_operator())
        {
            instruction.set_op(op);
        }
    }
}

/// Compacts the plain local stores under `live`, and whether it rewrote any instruction.
pub(super) fn apply_plain_local_stores(
    function: &mut Function,
    live: Option<&[RegisterSet]>,
) -> bool {
    live.is_some_and(|live| compact_binary_stores(function, live, PLAIN_LOCAL_COMPACT_RULES, &[]))
}

fn compact_binary_stores(
    function: &mut Function,
    live: &[RegisterSet],
    rules: &[CompactRule],
    triple_rules: &[TripleCompactRule],
) -> bool {
    let protected = protected_positions(
        &function.code,
        &function.wide,
        &function.handlers,
        function.parameter_end_pc,
        &function.binding_sites,
    );
    let mut changed = false;
    let mut pc = 0;
    while pc < function.code.len() {
        if function.code[pc].op() == NOP {
            pc += 1;
            continue;
        }
        match fuse_at(function, pc, live, rules, triple_rules, &protected) {
            Some(next) => {
                changed = true;
                pc = next;
            }
            None => pc += 1,
        }
    }
    changed
}

/// Fuses the instruction at `pc` with the live instructions after it, by the first triple rule that
/// matches or else the first pair rule, leaving `Nop`s behind. Returns the PC past the fused window.
fn fuse_at(
    function: &mut Function,
    pc: usize,
    live: &[RegisterSet],
    rules: &[CompactRule],
    triple_rules: &[TripleCompactRule],
    protected: &crate::bitset::BitSet,
) -> Option<usize> {
    // The window is the next instructions that are not `Nop`s, each fused one left in place
    // as a `Nop` by an earlier rewrite falling through.
    let first = function.code[pc];
    let second = next_live(&function.code, pc);
    let third = second.and_then(|second| next_live(&function.code, second));
    if let (Some(second_pc), Some(third_pc)) = (second, third)
        && !(pc + 1..=third_pc).any(|at| protected.contains(at))
        && let Some(replacement) = triple_rewrite(
            &function.code,
            live,
            triple_rules,
            first,
            second_pc,
            third_pc,
        )
    {
        function.code[pc] = replacement;
        function.code[second_pc] = Instr::new(
            NOP,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        function.code[third_pc] = Instr::new(
            NOP,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        return Some(third_pc + 1);
    }
    let second_pc =
        second.filter(|&second_pc| !(pc + 1..=second_pc).any(|at| protected.contains(at)))?;
    let replacement = pair_rewrite(&function.code, live, rules, first, second_pc)?;
    function.code[pc] = replacement;
    function.code[second_pc] = Instr::new(
        NOP,
        Register::from_raw(0),
        Register::from_raw(0),
        Register::from_raw(0),
        0,
    );
    Some(second_pc + 1)
}

/// The replacement of the three instructions `first` and the live instructions at `second_pc`
/// and `third_pc`, by the first triple rule that matches them with the registers live after.
fn triple_rewrite(
    code: &[Instr],
    live: &[RegisterSet],
    triple_rules: &[TripleCompactRule],
    first: Instr,
    second_pc: usize,
    third_pc: usize,
) -> Option<Instr> {
    let window = [first, code[second_pc], code[third_pc]];
    let [head, middle, tail] = window;
    let live_after = live.get(third_pc + 1).copied().unwrap_or(RegisterSet::MAX);
    triple_rules
        .iter()
        .filter(|rule| {
            rule.pattern
                .iter()
                .zip(window.iter())
                .all(|(set, instruction)| set.contains(instruction.op() as usize))
        })
        .find_map(|rule| (rule.replacement)(head, middle, tail, live_after))
}

/// The replacement of `first` and the live instruction at `second_pc`, by the first pair rule
/// that matches them with the registers live after.
fn pair_rewrite(
    code: &[Instr],
    live: &[RegisterSet],
    rules: &[CompactRule],
    first: Instr,
    second_pc: usize,
) -> Option<Instr> {
    let second_instruction = code[second_pc];
    let live_after = live.get(second_pc + 1).copied().unwrap_or(RegisterSet::MAX);
    rules
        .iter()
        .filter(|rule| {
            rule.first.contains(first.op() as usize) && rule.second == second_instruction.op()
        })
        .find_map(|rule| (rule.replacement)(first, second_instruction, live_after))
}

fn local_index_sources(
    first: Instr,
    second: Instr,
    mut index: Instr,
    live_after: RegisterSet,
) -> Option<Instr> {
    (index.operand_b().register_index() == Some(first.result_register())
        && index.operand_c().register_index() == Some(second.result_register())
        && first.local_slot() <= REGISTER_MASK.index()
        && second.local_slot() <= REGISTER_MASK.index()
        && register_dead(live_after, first.result_register().index())
        && register_dead(live_after, second.result_register().index()))
    .then_some(())?;
    index.set_operand_b(Operand::local(first.local_slot() as u16))?;
    index.set_operand_c(Operand::local(second.local_slot() as u16))?;
    Some(index)
}

fn binary_local_target(mut binary: Instr, store: Instr, live_after: RegisterSet) -> Option<Instr> {
    (store.register_a() == binary.result_register()
        && store.optional_register_b().is_none()
        && store.local_slot() <= REGISTER_MASK.index()
        && register_dead(live_after, binary.result_register().index()))
    .then(|| {
        binary.set_result_local_target(store.local_slot() as u16);
        binary
    })
}

fn local_inc_store(code: &[Instr]) -> Option<NumericLocalStoreTarget> {
    let [load, update, store, ..] = code else {
        return None;
    };
    (load.op().traits().has(Traits::LOCAL_BINDING_LOAD)
        && update.op().traits().has(Traits::INCREMENT_UPDATE)
        && update.register_b() == load.result_register()
        && update.boolean_flag().is_some()
        && store.op().traits().has(Traits::LOCAL_BINDING_STORE)
        && store.register_a() == update.result_register()
        && store.optional_register_b().is_none()
        && store.local_slot() == load.local_slot())
    .then(|| NumericLocalStoreTarget {
        register: update.result_register(),
        decrement: update.boolean_flag() == Some(true),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bytecode::NUMERIC_LOCAL_TARGET;

    #[test]
    fn local_update_fusion_is_a_data_rule() {
        let code = [
            Instr::new(
                Op::LoadLocal,
                Register::from_raw(2),
                Register::from_raw(0),
                Register::from_raw(0),
                4,
            ),
            Instr::new(
                Op::IncDec,
                Register::from_raw(3),
                Register::from_raw(2),
                Register::from_raw(0),
                0,
            ),
            Instr::new(
                Op::StoreLocal,
                Register::from_raw(3),
                Register::from_raw(0),
                Register::from_raw(0),
                4,
            ),
        ];
        assert_eq!(
            local_inc_store(&code),
            Some(NumericLocalStoreTarget {
                register: 3,
                decrement: false,
            })
        );
        let mut mismatch = code;
        mismatch[2].set_a(2);
        assert_eq!(local_inc_store(&mismatch), None);
        // Nonmatching opcodes do not have the update operand layout. Their
        // fields must never be decoded as if the pattern had matched.
        for non_update in [Op::Binary, Op::StoreLocal, Op::Return] {
            let mut mismatch = code;
            mismatch[1] = Instr::new(
                non_update,
                Register::from_raw(0),
                Register::from_raw(0),
                Register::from_raw(0),
                0,
            );
            assert_eq!(local_inc_store(&mismatch), None);
        }
    }

    /// A numeric-dispatch `Function` running `$code`, every field named as in `one_function!`.
    macro_rules! numeric_function {
        ($code:expr) => {
            Function {
                parent: None,
                name: None,
                inferred_name: None,
                kind: FunctionKind::Ordinary(Body::Plain),
                self_binding_slot: None,
                source_span: None,
                params: 0,
                length: 0,
                parameter_end_pc: 0,
                parameter_atoms: vec![].into(),
                rare: None,
                rest: false,
                constant_fields: Default::default(),
                super_home_atom: None,
                parameter_eval_arguments_error: false,
                unaliased_arguments: false,
                rest_alias: false,
                prototype_unobservable: false,
                arguments_slot: None,
                simple_parameters: true,
                strict: false,
                locals: 4,
                local_atoms: vec![].into(),
                environment_atoms: vec![].into(),
                selective_capture_slots: None,
                declared_functions: Default::default(),
                declared_captures: Default::default(),
                local_registers: Vec::new().into(),
                inherited_with_scope: false,
                lexical_atoms: vec![].into(),
                name_bindings: Default::default(),
                binding_sites: vec![].into(),
                source_positions: Default::default(),
                environment_clones: vec![].into(),
                code: $code,
                wide: vec![],
                registers: 3,
                dispatch: crate::bytecode::DispatchClass::Numeric,
                decoded: Default::default(),
                plain_locals: Default::default(),
                caches: Default::default(),
                lazy_flags: Default::default(),
                call_plan: Default::default(),
                handlers: vec![].into(),
                register_roots: Default::default(),
                undefined_register: None,
                parameter_registers: None,
                initial_register: Default::default(),
            }
        };
    }

    fn compact_and_remove_nops(function: &mut Function, live: &[RegisterSet]) {
        compact_binary_stores(function, live, NUMERIC_COMPACT_RULES, TRIPLE_COMPACT_RULES);
        crate::compile::rewrite::remove_nops(
            function,
            &mut None,
            &mut crate::compile::CompileScratch::default(),
        );
    }

    #[test]
    fn binary_store_compaction_requires_a_dead_temporary() {
        let code = [
            Instr::new(
                Op::Binary,
                Register::from_raw(2),
                Register::from_raw(0),
                Register::from_raw(1),
                8,
            ),
            Instr::new(
                Op::StoreLocal,
                Register::from_raw(2),
                Register::from_raw(0),
                Register::from_raw(0),
                3,
            ),
            Instr::new(
                Op::Return,
                Register::from_raw(0),
                Register::from_raw(0),
                Register::from_raw(0),
                0,
            ),
        ];
        let mut dead = numeric_function!(code.to_vec());
        compact_and_remove_nops(&mut dead, &[RegisterSet::default(); 4]);
        assert_eq!(dead.code.len(), 2);
        assert_eq!(dead.code[0].a(), NUMERIC_LOCAL_TARGET | 3);

        let mut live = numeric_function!(code.to_vec());
        compact_and_remove_nops(
            &mut live,
            &[
                RegisterSet::default(),
                RegisterSet::default(),
                crate::compile::liveness::register_bit(2),
                RegisterSet::default(),
            ],
        );
        assert_eq!(live.code.len(), 3);
    }

    #[test]
    fn local_index_compaction_requires_both_temporaries_dead() {
        let code = [
            Instr::new(
                Op::LoadLocal,
                Register::from_raw(0),
                Register::from_raw(0),
                Register::from_raw(0),
                2,
            ),
            Instr::new(
                Op::LoadLocal,
                Register::from_raw(1),
                Register::from_raw(0),
                Register::from_raw(0),
                3,
            ),
            Instr::new(
                Op::GetIndex,
                Register::from_raw(2),
                Register::from_raw(0),
                Register::from_raw(1),
                0,
            ),
            Instr::new(
                Op::Return,
                Register::from_raw(2),
                Register::from_raw(0),
                Register::from_raw(0),
                0,
            ),
        ];
        let mut dead = numeric_function!(code.to_vec());
        compact_and_remove_nops(
            &mut dead,
            &[
                RegisterSet::default(),
                RegisterSet::default(),
                RegisterSet::default(),
                crate::compile::liveness::register_bit(2),
                RegisterSet::default(),
            ],
        );
        assert_eq!(dead.code.len(), 2);
        assert_eq!(crate::bytecode::Operand(dead.code[0].b()).tag(), 3);
        assert_eq!(crate::bytecode::Operand(dead.code[0].c()).tag(), 3);

        let mut live = numeric_function!(code.to_vec());
        compact_and_remove_nops(
            &mut live,
            &[
                RegisterSet::default(),
                RegisterSet::default(),
                RegisterSet::default(),
                crate::compile::liveness::register_bit(0)
                    | crate::compile::liveness::register_bit(2),
                RegisterSet::default(),
            ],
        );
        assert_eq!(live.code.len(), 4);
    }
}
