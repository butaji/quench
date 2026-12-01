//! Compiled runtime tests: isa_lowering: private stores.

use super::*;

#[test]
fn private_store_commits_preserve_overlapping_bytes_and_zero_trips() {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    const BYTE_XOR: u8 = 7;
    const BYTE_OFFSET: usize = 1;
    let function = private_store_function(&*isa, BYTE_XOR, BYTE_OFFSET);
    let mut compiler = cranelift_codegen::Context::for_function(function);
    let code = compiler.compile(&*isa, &mut Default::default()).unwrap();
    let memory = CodeMemory::new(code.buffer.data()).unwrap();
    compiler.compute_cfg();
    compiler.compute_domtree();
    compiler.compute_loop_analysis();
    assert!(
        !compiler
            .func
            .layout
            .blocks()
            .filter(|block| compiler.loop_analysis.innermost_loop(*block).is_some())
            .flat_map(|block| compiler.func.layout.block_insts(block))
            .any(|inst| compiler.func.dfg.insts[inst].opcode().can_store()),
        "{}",
        compiler.func
    );
    // SAFETY: the verified signature receives an aligned, live word and a count.
    let run: unsafe extern "C" fn(*mut u64, u64) = unsafe { std::mem::transmute(memory.pointer()) };
    const SENTINEL: u64 = 0x9182_7364_5546_3728;
    for count in [0, 1, 2, 17, 257] {
        let mut actual = SENTINEL;
        let mut expected = SENTINEL.to_ne_bytes();
        if count != 0 {
            expected[..size_of::<u32>()].copy_from_slice(&1_u32.to_ne_bytes());
            expected[BYTE_OFFSET] = 1 ^ BYTE_XOR;
        }
        unsafe {
            run(&mut actual, count);
        }
        assert_eq!(actual.to_ne_bytes(), expected, "count={count}");
    }
}
