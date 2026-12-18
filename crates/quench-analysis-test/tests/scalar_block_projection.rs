//! Integration checks for the settled scalar-block rewrite in entry compilation.
use quench_runtime::bytecode::{Op, WideInstruction};
use quench_runtime::{Engine, ExecutionRequest, ResidualProgram, SourceKind};

fn compile(source: &str) -> ResidualProgram {
    Engine::compile_entry(ExecutionRequest {
        source,
        name: "scalar-block.mjs",
        kind: SourceKind::Module,
    })
    .unwrap_or_else(|errors| panic!("{errors:?}"))
}

fn instructions(source: &str) -> Vec<WideInstruction> {
    let program = compile(source);
    program.function(0).instructions().collect()
}

fn has_closed_counted_loop(code: &[WideInstruction]) -> bool {
    code.windows(4).enumerate().any(|(head, rows)| {
        let [compare, add, increment, backedge] = rows else {
            unreachable!()
        };
        compare.op() == Op::JumpBinaryFalse
            && add.op() == Op::Binary
            && increment.op() == Op::IncDec
            && backedge.op() == Op::Jump
            && backedge.jump_target() as usize == head
            && compare.operand_b().register_index() == Some(increment.register_a())
    })
}

fn preserves_postfix_value(code: &[WideInstruction]) -> bool {
    code.windows(3).any(|rows| {
        let [conversion, increment, save] = rows else {
            unreachable!()
        };
        conversion.op() == Op::ToNumeric
            && increment.op() == Op::IncDec
            && save.op() == Op::Move
            && increment.register_in(quench_runtime::bytecode::InstructionField::B)
                == Some(conversion.result_register())
            && save.operand_b().register_index() == Some(conversion.result_register())
    })
}

fn has_joined_loop(code: &[WideInstruction]) -> bool {
    code.iter()
        .enumerate()
        .any(|(pc, row)| row.op() == Op::Jump && (row.jump_target() as usize) < pc)
        && code.iter().any(|row| row.op() == Op::JumpFalse)
}

fn preserves_joined_alias(code: &[WideInstruction]) -> bool {
    code.iter().enumerate().any(|(pc, row)| {
        if row.op() != Op::Move {
            return false;
        }
        let alias = row.result_register();
        let Some(later) = code.get(pc + 1..) else {
            return false;
        };
        later
            .iter()
            .any(|next| next.op() == Op::Binary && next.result_register() == alias)
            && later.iter().any(|next| {
                next.op() == Op::Binary && next.operand_c().register_index() == Some(alias)
            })
            && later.iter().any(|next| {
                next.op() == Op::Move && next.operand_b().register_index() == Some(alias)
            })
    })
}

#[test]
fn scalar_loop_retains_the_closed_reducer_shape() {
    let source = r#"
        const limit = Number(process.argv[2] || 0);
        let sum = 0;
        for (let i = 0; i < limit; ++i) sum = sum + 2;
        console.log(sum);
    "#;
    let code = instructions(source);
    assert!(has_closed_counted_loop(&code), "{code:?}");
}

#[test]
fn copy_live_after_postfix_increment_is_not_retargeted() {
    let source = r#"
        const limit = Number(process.argv[2] || 0);
        let old = -1;
        for (let i = 0; i < limit; i++) old = i++;
        console.log(old);
    "#;
    let code = instructions(source);
    assert!(preserves_postfix_value(&code), "{code:?}");
}

#[test]
fn joined_and_loop_carried_fixture_has_branch_and_backedge() {
    let source = r#"
        const limit = Number(process.argv[2] || 0);
        let total = 0, carried = -1;
        for (let i = 0; i < limit; ++i) {
            let copied;
            if (i & 1) copied = i;
            else copied = i + 1;
            carried = copied;
            total = total + copied;
        }
        console.log(total, carried);
    "#;
    let code = instructions(source);
    assert!(has_joined_loop(&code), "{code:?}");
    assert!(preserves_joined_alias(&code), "{code:?}");
}

#[test]
fn handler_fixture_reaches_entry_with_handler_metadata() {
    let source = r#"
        const limit = Number(process.argv[2] || 0);
        let sum = 0;
        try {
            for (let i = 0; i < limit; i++) sum = sum + 2;
        } catch (error) {
            console.log(error);
        }
        console.log(sum);
    "#;
    let program = compile(source);
    assert!(!program.function(0).handlers.is_empty());
}
