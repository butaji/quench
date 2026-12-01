//! Compiled runtime tests: isa_lowering: conditional masks.

use super::*;

#[test]
fn conditional_xor_masks_preserve_integer_words_and_bit_positions() {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    for ty in [types::I8, types::I16, types::I32, types::I64] {
        let word = u64::MAX >> (u64::BITS - ty.bits());
        let sign = 1_u64 << (ty.bits() - 1);
        for tested in (0..ty.bits()).map(|bit| 1_u64 << bit).chain([0, word]) {
            for invert in [false, true] {
                for comparison in [None, Some(IntCC::Equal), Some(IntCC::NotEqual)] {
                    for factored in [false, true] {
                        let function = conditional_xor_function(
                            &*isa, ty, tested, invert, comparison, factored,
                        );
                        let mut compiler = cranelift_codegen::Context::for_function(function);
                        compiler.compile(&*isa, &mut Default::default()).unwrap();
                        if tested.is_power_of_two() {
                            assert_no_select(&compiler, ty, tested, invert);
                        }
                        let (_memory, run) = load_three_word_function(&compiler);
                        assert_conditional_xor_results(
                            run,
                            ConditionalXor {
                                ty,
                                tested,
                                invert,
                                comparison,
                                factored,
                                word,
                                sign,
                            },
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn masked_integer_conditions_preserve_width_polarity_and_other_uses() {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    for ty in [types::I8, types::I16, types::I32, types::I64] {
        let word_mask = u64::MAX >> (u64::BITS - ty.bits());
        let sign_bit = 1_u64 << (ty.bits() - 1);
        for mask in [0, 1, sign_bit, sign_bit | 1, word_mask, 0x55 & word_mask] {
            for condition in [None, Some(IntCC::Equal), Some(IntCC::NotEqual)] {
                let function = masked_condition_function(&*isa, ty, mask, condition);
                let code =
                    compile_native_function(function, isa.as_ref(), usize::MAX, CodeMemory::new)
                        .unwrap();
                let run = unsafe {
                    std::mem::transmute::<*mut u8, unsafe extern "C" fn(u64, u64, u64) -> u64>(
                        code.pointer(),
                    )
                };
                assert_masked_condition_results(run, ty, mask, condition, sign_bit, word_mask);
            }
        }
    }
}
