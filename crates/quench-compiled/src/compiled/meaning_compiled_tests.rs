use crate::compiled_ext_traits::*;
use cranelift_codegen::ir::{self, types};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use quench_runtime::bytecode::{Register, WideInstruction};
use quench_runtime::staged::CallForm;
use quench_runtime::staged::meaning::{
        is_binary, is_binary_arithmetic, is_get_field, is_jump_binary_false, is_load_this,
        is_numeric_binary, is_numeric_unary, is_unary, loads_name, stitchable, stores_name,
    };

use oxc_ast::ast::BinaryOperator;
use quench_runtime::bytecode::{Op, Operand, RETURN_REGISTER};

#[test]
fn a_plain_numeric_binary_is_stitchable_as_its_completing_form_is() {
    // `a * b` into a temporary decodes to its Number operation; a stitched inline admits it as it admits
    // the same record returning (c_call_leaf's callee: `(a * b) | 0`).
    let (b, c) = (Operand::register(0).0, Operand::register(1).0);
    let plain = WideInstruction::new(Op::Binary, 2, b, c, BinaryOperator::Multiplication as u32);
    let returning = WideInstruction::new(
        Op::Binary,
        RETURN_REGISTER | 2,
        b,
        c,
        BinaryOperator::BitwiseOR as u32,
    );
    assert!(
        crate::compiled::meaning_compiled::is_binary_arithmetic(plain)
            && crate::compiled::meaning_compiled::stitchable(plain)
    );
    assert!(
        crate::compiled::meaning_compiled::is_binary_arithmetic(returning)
            && crate::compiled::meaning_compiled::stitchable(returning)
    );
}
