//! The code arena (`ql::clif::code`): a unit of two functions, one calling the other by a relative
//! call, is linked into one block, runs, and its block's pages are reused once it is freed. This
//! file is its own test process: the global arena is shared by the tests in it.
#![cfg(feature = "clif")]

use cranelift_codegen::Context;
use cranelift_codegen::ir::{AbiParam, InstBuilder, types};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use ql::clif::code::{self, Unit};

fn isa() -> cranelift_codegen::isa::OwnedTargetIsa {
    let mut flags = settings::builder();
    flags.set("opt_level", "speed").expect("opt_level");
    cranelift_native::builder().expect("host isa").finish(settings::Flags::new(flags)).expect("host isa flags")
}

#[test]
fn linked_unit_runs_and_its_block_is_reused() {
    let mut unit = Unit::new(isa(), std::iter::empty());
    let mut sig = unit.make_signature();
    sig.returns.push(AbiParam::new(types::I64));
    let leaf = unit.declare("leaf", &sig);
    let top = unit.declare("top", &sig);
    let mut ctx = Context::new();
    let mut fctx = FunctionBuilderContext::new();

    ctx.func.signature = sig.clone();
    {
        let mut b = FunctionBuilder::new(&mut ctx.func, &mut fctx);
        let entry = b.create_block();
        b.switch_to_block(entry);
        let v = b.ins().iconst(types::I64, 41);
        b.ins().return_(&[v]);
        b.seal_all_blocks();
        b.finalize(unit.target_config());
    }
    unit.define(leaf, &mut ctx).expect("define leaf");
    ctx.clear();

    ctx.func.signature = sig.clone();
    {
        let mut b = FunctionBuilder::new(&mut ctx.func, &mut fctx);
        let entry = b.create_block();
        b.switch_to_block(entry);
        let callee = unit.func_ref(leaf, b.func);
        let call = b.ins().call(callee, &[]);
        let r = b.inst_results(call)[0];
        let one = b.ins().iconst(types::I64, 1);
        let sum = b.ins().iadd(r, one);
        b.ins().return_(&[sum]);
        b.seal_all_blocks();
        b.finalize(unit.target_config());
    }
    unit.define(top, &mut ctx).expect("define top");
    ctx.clear();

    let mut arena = code::global();
    let linked = unit.link(&mut arena).expect("link");
    let run: extern "C" fn() -> i64 = unsafe { std::mem::transmute::<usize, extern "C" fn() -> i64>(linked.addr(top)) };
    assert_eq!(run(), 42);
    let block = linked.block;
    assert!(block.len >= 4096 && block.len.is_multiple_of(4096), "a global block is whole pages");

    arena.free(block);
    let again = arena.alloc(block.len).expect("alloc after free");
    assert_eq!(again.addr, block.addr, "the freed run is the first fit for its size");
    arena.free(again);
}
