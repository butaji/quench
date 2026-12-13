use crate::compiled_ext_traits::*;
use cranelift_codegen::ir::{self, types};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use quench_runtime::ValueType;
use quench_runtime::bytecode::Function;
use quench_runtime::typed_ir::language_bit;

use crate::compiled::declared_checks::*;
use quench_runtime::typed_ir::ANY_LANGUAGES;

#[test]
fn each_declared_set_gets_one_check_kind() {
    assert_eq!(EntryCheck::of(NUMBER), Some(EntryCheck::Number));
    assert_eq!(EntryCheck::of(STRING), Some(EntryCheck::String));
    assert_eq!(EntryCheck::of(ARRAY), Some(EntryCheck::Array));
    assert_eq!(EntryCheck::of(OBJECT_PLAIN), Some(EntryCheck::PlainObject));
    assert_eq!(
        EntryCheck::of(STRING | UNDEFINED),
        Some(EntryCheck::Languages(STRING | UNDEFINED))
    );
    assert_eq!(EntryCheck::of(0), None);
    assert_eq!(EntryCheck::of(ANY_LANGUAGES), None);
}
