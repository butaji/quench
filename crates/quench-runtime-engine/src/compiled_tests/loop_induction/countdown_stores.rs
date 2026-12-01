//! Compiled runtime tests: loop_induction: countdown stores.

use super::*;

#[test]
fn countdown_induction_preserves_words_checkpoints_and_labels() {
    let isa = countdown_isa();
    let mut executions = 0;
    let mut optimized = 0;
    for ty in [types::I8, types::I16, types::I32, types::I64] {
        let width = ty.bits();
        let mask = u64::MAX >> (u64::BITS - width);
        let (min, max) = signed_width_bounds(width);
        let starts: Vec<_> = if ty == types::I8 {
            (min..=max).collect()
        } else {
            vec![min, min + 1, -7, -1, 0, 1, max - 17, max - 1]
        };
        for step in [1_i64, -1] {
            for &start in &starts {
                let function = countdown_function(&*isa, ty, start, step);
                let mut compiler = cranelift_codegen::Context::for_function(function);
                compiler.compile(&*isa, &mut Default::default()).unwrap();
                let code = compiler.compiled_code().unwrap();
                let memory = CodeMemory::new(code.buffer.data()).unwrap();
                assert_countdown_value_labels(&compiler, code, ty, start);
                if countdown_loop_is_optimized(&compiler.func, start, step, min) {
                    optimized += 1;
                }
                executions += run_countdown_bounds(&memory, ty, start, step, min, max, mask);
            }
        }
    }
    assert!(executions >= (1_usize << u8::BITS) * (1_usize << u8::BITS) * 4);
    assert!(
        optimized >= 3 * 4,
        "each width must optimize both directions from zero and increasing from signed minimum"
    );
}

/// The optimizing native ISA the countdown loops are compiled for.
fn countdown_isa() -> std::sync::Arc<dyn cranelift_codegen::isa::TargetIsa> {
    use cranelift_codegen::settings::Configurable;
    let mut flags = cranelift_codegen::settings::builder();
    flags.set("opt_level", "speed").unwrap();
    flags.set("enable_verifier", "true").unwrap();
    flags.set("machine_code_cfg_info", "true").unwrap();
    let isa = cranelift_native::builder()
        .unwrap()
        .finish(cranelift_codegen::settings::Flags::new(flags))
        .unwrap();
    isa
}
