//! Emitted object slot tests: object reads.

use super::*;





fn assert_one_cold_block(function: &ir::Function, isa: &dyn cranelift_codegen::isa::TargetIsa) {
    cranelift_codegen::verify_function(&function, &*isa).unwrap();
    assert_eq!(
        function
            .layout
            .blocks()
            .filter(|block| function.layout.is_cold(*block))
            .count(),
        1
    );
}



