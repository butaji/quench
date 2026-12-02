use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::bytecode::Class;
use quench_runtime::typed_ir::IntRange;
#[path = "tests/inductive_integers.rs"]
mod inductive_integers;
#[path = "tests/native_calls.rs"]
mod native_calls;
#[path = "tests/overflow_proofs.rs"]
mod overflow_proofs;

fn loop_span(instructions: &[quench_runtime::bytecode::WideInstruction]) -> (usize, usize) {
    let edges: Vec<_> = instructions
        .iter()
        .enumerate()
        .filter_map(|(pc, instruction)| {
            instruction
                .op()
                .control_flow_layout()
                .jumps()
                .then(|| instruction.jump_target() as usize)
                .filter(|target| *target <= pc)
                .map(|target| (target, pc))
        })
        .collect();
    let header = edges.iter().map(|(header, _)| *header).min().unwrap();
    let back = edges
        .iter()
        .filter(|(target, _)| *target == header)
        .map(|(_, pc)| *pc)
        .max()
        .unwrap();
    (header, back)
}

fn initializing_homes(
    instructions: &[quench_runtime::bytecode::WideInstruction],
    header: usize,
    count: usize,
) -> Vec<Register> {
    instructions[..header]
        .iter()
        .filter(|instruction| instruction.op().is_move() && instruction.register_b() == 2)
        .map(|instruction| instruction.result_register())
        .take(count)
        .collect()
}

fn candidate_homes(size: usize, homes: &[Register]) -> quench_runtime::dataflow::BitSet {
    let mut candidates: quench_runtime::dataflow::BitSet =
        quench_runtime::dataflow::BitSet::with_capacity(size);
    for register in homes {
        candidates.insert(usize::from(*register));
    }
    candidates
}

fn overflow_steps(instructions: &[quench_runtime::bytecode::WideInstruction]) -> Vec<usize> {
    use quench_runtime::vm::operations::NumberArithmetic;
    instructions
        .iter()
        .enumerate()
        .filter(|(_, instruction)| {
            instruction.op().class() == Class::IncDec
                || (instruction.op().js_denotation()
                    == quench_runtime::bytecode::JsDenotation::NumericBinary
                    && NumberArithmetic::from_js_instruction(
                        instruction.op(),
                        instruction.binary_operator(),
                    )
                    .is_some())
        })
        .map(|(pc, _)| pc)
        .collect()
}

fn infer_inductive(body: &str, names: &[&str]) -> (Vec<Type>, Vec<Register>) {
    let program = quench_runtime::Engine::specialize(
        &format!("function loop(n,flag,seed){{{body}}}"),
        "inductive.js",
    )
    .unwrap();
    let function = program.function(1);
    let instructions: Vec<_> = function.instructions().collect();
    let leaders = super::super::lane_region::leaders(&instructions);
    let (header, back) = loop_span(&instructions);
    // These fixtures initialize the tested homes from their third input.
    // Promoted locals need not retain debugger names in the bytecode.
    let homes = initializing_homes(&instructions, header, names.len());
    assert_eq!(
        homes.len(),
        names.len(),
        "candidate homes {names:?}: {}",
        program.disassemble()
    );
    let mut initial = vec![Type::ANY; usize::from(function.registers)];
    let candidates = candidate_homes(initial.len(), &homes);
    inductive_int32(
        &mut initial,
        candidates,
        header..=back,
        &instructions,
        &leaders,
        &program.constants,
        &super::super::region_facts::writes,
        &|_| None,
        false,
        &[],
        Observed::NONE,
    );
    (initial, homes)
}

#[test]
fn joins_widen_only_the_reached_block_and_converge_after_storage_growth() {
    let mut facts = Facts {
        offsets: vec![None; 4],
        types: Vec::new(),
        registers: 2,
        ..Facts::default()
    };
    assert!(facts.merge(2, &[Type::INT32, Type::direct_object(7)]));
    assert!(facts.merge(0, &[Type::NUMBER, Type::ANY]));
    assert!(facts.merge(2, &[Type::NUMBER, Type::direct_object(8)]));
    let widened = [Type::NUMBER, Type::DIRECT_OBJECT_FAMILY];
    assert_eq!(facts.at(2), Some(widened.as_slice()));
    assert_eq!(facts.at(0), Some([Type::NUMBER, Type::ANY].as_slice()));
    assert!(facts.at(1).is_none());
    assert!(!facts.merge(2, &[Type::INT32, Type::direct_object(7)]));
    assert!(!facts.merge(4, &[Type::ANY, Type::ANY]));
}

#[test]
fn zero_register_blocks_keep_reachability_without_allocating_type_rows() {
    let mut facts = Facts {
        offsets: vec![None; 3],
        types: Vec::new(),
        registers: 0,
        ..Facts::default()
    };
    assert!(facts.merge(2, &[]));
    assert!(facts.merge(0, &[]));
    assert!(!facts.merge(2, &[]));
    assert_eq!(facts.at(0), Some([].as_slice()));
    assert!(facts.at(1).is_none());
    assert_eq!(facts.at(2), Some([].as_slice()));
    assert!(facts.types.is_empty());
}

/// The unit PCs of `source`'s first function whose int32 arithmetic or step the run proves
/// overflow-free, and the PCs of all its arithmetic and steps, entered with register 0 typed
/// `input` and guarded to the `entering` ranges.
fn overflow_proofs_entered(
    source: &str,
    input: Type,
    entering: &[(Register, IntRange)],
) -> (Vec<usize>, Vec<usize>) {
    let program = quench_runtime::Engine::specialize(source, "ranges.js").unwrap();
    let function = program.function(1);
    let instructions: Vec<_> = function.instructions().collect();
    let leaders = super::super::region_facts::leaders(&instructions);
    let mut initial = vec![Type::ANY; usize::from(function.registers)];
    initial[0] = input;
    let text = Text {
        entry: 0,
        instructions: &instructions,
        leaders: &leaders,
        constants: &program.constants,
        written: &super::super::region_facts::writes,
        own_shape: &|_| None,
        native_calls: false,
        raises: &[],
    };
    let seeds = Seeds {
        entering,
        ..Seeds::observing(Observed::NONE)
    };
    let mut free = Vec::new();
    analyze_text(&text, &initial, seeds).replay(&text, seeds, |pc, point| {
        if point.overflow_free(&program.constants, instructions[pc]) {
            free.push(pc);
        }
    });
    let steps = overflow_steps(&instructions);
    (free, steps)
}

fn overflow_proofs(source: &str) -> (Vec<usize>, Vec<usize>) {
    overflow_proofs_entered(source, Type::ANY, &[])
}

fn get_index_reads(
    instructions: &[quench_runtime::bytecode::WideInstruction],
    byte: Type,
) -> Vec<ObservedRead> {
    instructions
        .iter()
        .enumerate()
        .filter(|(_, instruction)| instruction.op().is_get_index())
        .map(|(pc, _)| ObservedRead {
            pc,
            ty: byte,
            kind: None,
        })
        .collect()
}

#[test]
fn a_seeded_typed_array_load_types_its_register_with_the_kinds_range() {
    use quench_runtime::tier_surface::TypedArrayKind as Kind;
    let program = quench_runtime::Engine::specialize(
        "function run(d){let c=0;for(let i=0;i<100;i++){c=(c^d[i])&255;}return c;}",
        "typed.js",
    )
    .unwrap();
    let function = program.function(1);
    let instructions: Vec<_> = function.instructions().collect();
    let leaders = super::super::region_facts::leaders(&instructions);
    let byte = quench_runtime::staged::typed_elements::NativeKind::new(Kind::Uint8)
        .unwrap()
        .element_type();
    let reads = get_index_reads(&instructions, byte);
    assert!(!reads.is_empty());
    let initial = vec![Type::ANY; usize::from(function.registers)];
    let text = Text {
        entry: 0,
        instructions: &instructions,
        leaders: &leaders,
        constants: &program.constants,
        written: &super::super::region_facts::writes,
        own_shape: &|_| None,
        native_calls: false,
        raises: &[],
    };
    let seeds = Seeds {
        observed: Observed(&reads),
        ..Seeds::observing(Observed::NONE)
    };
    let mut loaded = Vec::new();
    analyze_text(&text, &initial, seeds).replay(&text, seeds, |pc, point| {
        for read in reads.iter().filter(|read| read.pc + 1 == pc) {
            loaded.push(point.types[usize::from(instructions[read.pc].result_register())]);
        }
    });
    assert_int32_loaded(&loaded, byte);
}

fn assert_int32_loaded(loaded: &[Type], byte: Type) {
    assert!(
        !loaded.is_empty() && loaded.iter().all(|ty| *ty == byte),
        "{loaded:?}"
    );
    assert_eq!(
        byte.machine(),
        Type::INT32,
        "an int32 representation, not a Float64 one"
    );
}

#[test]
fn a_register_below_another_is_a_relation_that_dies_with_either_write_and_survives_a_call() {
    use super::lengths::Relations;
    use quench_runtime::vm::operations::NumberRelation;
    let (index, bound, copy) = (0, 1, 2);
    let mut relations = Relations::new(3);
    relations.bound(
        NumberRelation::LessThan,
        [Operand::register(index), Operand::register(bound)],
    );
    assert_eq!(relations.under[usize::from(index)], Some(bound));
    relations.copy(copy, index);
    assert_eq!(
        relations.under[usize::from(copy)],
        Some(bound),
        "a copy of an index is below the same bound"
    );
    relations.clear();
    assert_eq!(
        relations.under[usize::from(index)],
        Some(bound),
        "a bound on a value outlives what changes a length"
    );
    relations.kill(bound);
    assert!(
        relations.under.iter().all(Option::is_none),
        "the bound's write retires every relation to it"
    );
    relations.bound(
        NumberRelation::GreaterThan,
        [Operand::register(bound), Operand::register(index)],
    );
    assert_eq!(
        relations.under[usize::from(index)],
        Some(bound),
        "`bound > index` bounds the same register"
    );
    relations.kill(index);
    assert!(relations.under[usize::from(index)].is_none());
}
