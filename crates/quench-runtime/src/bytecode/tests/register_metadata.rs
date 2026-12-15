//! Bytecode tests: register metadata.

use super::*;

#[test]
fn register_outputs_distinguish_local_indices_and_optional_encoding() {
    let mut numeric = WideInstruction::new(Op::Binary, 1, 0, 0, 0);
    assert_eq!(numeric.defined_register(), Some(Register::from_raw(1)));
    assert_eq!(numeric.written_registers().collect::<Vec<_>>(), [Register::from_raw(1)]);
    let local = numeric.result_register().raw() + 1;
    numeric.set_result_local_target(Register::from_raw(local));
    assert_eq!(numeric.numeric_local_target(), Some(local));
    assert_eq!(numeric.defined_register(), None);
    assert_eq!(numeric.written_registers().count(), 0);

    let mut store = WideInstruction::new(Op::StoreLocalPlain, 1, NO_OPTIONAL_REGISTER.raw(), 0, 0);
    assert_eq!(store.written_registers().count(), 0);
    store.set_optional_register_b(Some(Register::from_raw(2)));
    assert_ne!(
        store.b(),
        2,
        "the operand is a biased encoding, not a register index"
    );
    assert_eq!(store.written_registers().collect::<Vec<_>>(), [Register::from_raw(2)]);
    let name_call = WideInstruction::new(Op::LoadNameCall, 1, 2, 0, 0);
    assert_eq!(
        name_call.written_registers().collect::<Vec<_>>(),
        [Register::from_raw(1), Register::from_raw(2)]
    );
}

#[test]
fn register_row_trait_tags_exactly_the_register_move_local_and_jump_rows() {
    let tagged: Vec<Op> = (0..Op::COUNT)
        .filter_map(Op::from_index)
        .filter(|op| op.traits().has(Traits::REGISTER_ROW))
        .collect();
    // `tagged` is in table order, which the catalog may change.
    let mut expected = [
        Op::Move,
        Op::LoadLocalPlain,
        Op::StoreLocalPlain,
        Op::Jump,
        Op::JumpFalse,
        Op::JumpTrue,
    ];
    expected.sort_by_key(|op| *op as u16);
    assert_eq!(tagged, expected);
}

#[test]
fn implicit_receivers_are_shared_by_activations_and_arrow_chains() {
    for (source, expected) in [
        ("function make() { return x => { this.x = x; }; }", true),
        (
            "'use strict'; function make() { return x => { this.x = x; }; }",
            true,
        ),
        ("function make() { return () => this.run(); }", true),
        ("function make() { return () => () => this.x; }", true),
        ("function make() { return x => x + 1; }", false),
    ] {
        let program = crate::Engine::specialize(source, "receiver.js").unwrap();
        let mut arrows = 0;
        for index in 0..program.function_count() {
            let function = program.function(index);
            if function.kind.is_arrow() {
                let id = index as u32;
                assert_eq!(
                    activation_reads_this(&program, function),
                    expected,
                    "{source}"
                );
                assert_eq!(
                    arrow_chain_reads_implicit_bindings(&program, id),
                    expected,
                    "{source}"
                );
                assert!(
                    !arrow_chain_reads_bindings_beside_this(&program, id),
                    "{source}"
                );
                arrows += 1;
            }
        }
        assert!(arrows > 0, "{source}");
    }
}
