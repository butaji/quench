//! Lane region lowering tests: calls and callbacks.

use super::*;

#[test]
fn call_effect_retires_nullable_shapes_without_losing_null_alternatives() {
    use super::*;
    let null = Type::language(quench_runtime::ValueType::Null);
    let mut state = State::canonical(1);
    state.values[0] =
        RegisterFact::definition(Type::direct_object(3).join(null), Representation::Tagged);
    state.call_effect();
    assert_eq!(
        state.values[0].value.ty,
        Type::DIRECT_OBJECT_FAMILY.join(null)
    );
    assert_eq!(
        state.values[0].value.ty.direct_object_part(),
        Some(Type::DIRECT_OBJECT_FAMILY)
    );
}

#[test]
fn callback_edges_retire_only_reachable_interrupt_ownership_proofs() {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    for callback_returns_to_loop in [false, true] {
        let mut function = ir::Function::new();
        let mut context = FunctionBuilderContext::new();
        let mut builder = FunctionBuilder::new(&mut function, &mut context);
        let blocks = [(); 4].map(|_| builder.create_block());
        let mut polls = smallvec::SmallVec::<[ir::Inst; INLINE_EFFECT_EDGES]>::new();
        for (index, block) in blocks.into_iter().enumerate() {
            builder.switch_to_block(block);
            let value = builder.ins().iconst(types::I8, 1);
            let ir::ValueDef::Result(inst, _) = builder.func.dfg.value_def(value) else {
                unreachable!()
            };
            polls.push(inst);
            match index {
                0 => {
                    builder.ins().jump(blocks[1], &[]);
                }
                1 => {
                    builder.ins().brif(value, blocks[1], &[], blocks[2], &[]);
                }
                2 if callback_returns_to_loop => {
                    builder.ins().brif(value, blocks[1], &[], blocks[3], &[]);
                }
                2 => {
                    builder.ins().jump(blocks[3], &[]);
                }
                _ => {
                    builder.ins().return_(&[]);
                }
            }
        }
        builder.seal_all_blocks();
        builder.finalize(isa.frontend_config());
        assert_polls_retired_per_edge(&function, &polls, blocks, callback_returns_to_loop);
    }
}

fn assert_polls_retired_per_edge(
    function: &ir::Function,
    polls: &smallvec::SmallVec<[ir::Inst; INLINE_EFFECT_EDGES]>,
    blocks: [ir::Block; 4],
    callback_returns_to_loop: bool,
) {
    for (edge, kept) in [
        (blocks[0], 0),
        (blocks[2], if callback_returns_to_loop { 1 } else { 2 }),
        (blocks[3], 3),
    ] {
        let mut selected = polls.clone();
        retain_closed_polls(&function, &[edge], &mut selected);
        assert_eq!(selected.as_slice(), &polls[..kept]);
    }
}
