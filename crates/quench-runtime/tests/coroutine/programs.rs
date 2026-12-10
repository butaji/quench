//! Bytecode program builders for `tests/coroutine.rs`.

use super::support::{add_simple_fn, call_ins, finish_driver_program, load_global};
use quench_runtime::ResidualProgram;
use quench_runtime::bytecode::{
    Handler, ImmediateLayout, Instr, KeyRule, Op, Operand, ProgramBuilder, RETURN_REGISTER,
    ThrownValueSlot,
};
use quench_runtime::vm::operations::binary_operator;

fn add_ret_three_call(b: &mut ProgramBuilder, cu: u32, cs: [u32; 3], ret_reg: u16) -> Vec<Instr> {
    vec![
        load_global(b, 0, "ret_three"),
        Instr::new(Op::LoadConst, 1, 0, 0, cu),
        Instr::new(Op::LoadConst, 2, 0, 0, cs[0]),
        Instr::new(Op::LoadConst, 3, 0, 0, cs[1]),
        Instr::new(Op::LoadConst, 4, 0, 0, cs[2]),
        call_ins(ret_reg, 0, 1, 2, 3),
    ]
}

pub(super) fn setup_multi_return_program() -> ResidualProgram {
    let mut b = ProgramBuilder::new(KeyRule::TypedValue, "multi_return");
    let cu = b.const_undefined();
    let cs = [
        b.const_exact_int(10),
        b.const_exact_int(20),
        b.const_exact_int(30),
    ];
    let c99 = b.const_exact_int(99);
    b.reserve_function();
    let c_fwd = add_ret_three_call(&mut b, cu, cs, 0 | RETURN_REGISTER);
    let f_fwd = add_simple_fn(&mut b, Some(0), 0, 0, 6, vec![], c_fwd);
    let mut c_clear = add_ret_three_call(&mut b, cu, cs, 5);
    c_clear.extend([
        Instr::new(Op::LoadConst, 0, 0, 0, c99),
        Instr::new(Op::Return, 0, 0, 0, 0),
    ]);
    let f_clear = add_simple_fn(&mut b, Some(0), 0, 0, 6, vec![], c_clear);
    let mut c_nc = add_ret_three_call(&mut b, cu, cs, 5);
    c_nc.extend([
        load_global(&mut b, 0, "ret_one"),
        Instr::new(Op::LoadConst, 2, 0, 0, c99),
        call_ins(0 | RETURN_REGISTER, 0, 1, 2, 1),
    ]);
    let f_nc = add_simple_fn(&mut b, Some(0), 0, 0, 6, vec![], c_nc);
    let c_zero = vec![
        load_global(&mut b, 0, "ret_zero"),
        Instr::new(Op::LoadConst, 1, 0, 0, cu),
        call_ins(0 | RETURN_REGISTER, 0, 1, 2, 0),
    ];
    let f_zero = add_simple_fn(&mut b, Some(0), 0, 0, 3, vec![], c_zero);
    finish_driver_program(b, &[f_fwd, f_clear, f_nc, f_zero])
}

fn build_nested_yield_leaf(b: &mut ProgramBuilder, cu: u32) -> u32 {
    let (c11, c22, c33) = (
        b.const_exact_int(11),
        b.const_exact_int(22),
        b.const_exact_int(33),
    );
    let (c1, c2) = (b.const_exact_int(1), b.const_exact_int(2));
    let code = vec![
        load_global(b, 0, "co_yield"),
        Instr::new(Op::LoadConst, 1, 0, 0, cu),
        Instr::new(Op::LoadConst, 2, 0, 0, c11),
        Instr::new(Op::LoadConst, 3, 0, 0, c22),
        Instr::new(Op::LoadConst, 4, 0, 0, c33),
        call_ins(5, 0, 1, 2, 3),
        load_global(b, 0, "take_extra_packed"),
        Instr::new(Op::Move, 6, 5, 0, 0),
        call_ins(5, 0, 1, 6, 1),
        Instr::new(Op::LoadConst, 2, 0, 0, c1),
        Instr::new(Op::LoadConst, 3, 0, 0, c2),
        Instr::new(Op::GetIndex, 6, 5, 2, 0),
        Instr::new(Op::GetIndex, 7, 5, 3, 0),
        Instr::new(
            Op::Binary,
            2,
            Operand::register(6).0,
            Operand::register(7).0,
            binary_operator::Addition,
        ),
        Instr::new(Op::LoadLocal, 0, 0, 0, 0),
        Instr::new(
            Op::Binary,
            3,
            Operand::register(2).0,
            Operand::register(0).0,
            binary_operator::Addition,
        ),
        Instr::new(Op::Return, 3, 0, 0, 0),
    ];
    add_simple_fn(b, Some(0), 1, 1, 8, vec![], code)
}

fn add_nested_yield_entry(b: &mut ProgramBuilder, cu: u32) -> u32 {
    add_simple_fn(
        b,
        Some(0),
        1,
        1,
        6,
        vec![],
        vec![
            Instr::new(Op::LoadConst, 1, 0, 0, cu),
            Instr::new(Op::LoadLocal, 2, 0, 0, 0),
            Instr::new(
                Op::CallKnown,
                3,
                2,
                0,
                ImmediateLayout::call_immediate(2, 1, false, false),
            ),
            Instr::new(Op::LoadLocal, 0, 0, 0, 0),
            Instr::new(
                Op::Binary,
                4,
                Operand::register(0).0,
                Operand::register(3).0,
                binary_operator::Addition,
            ),
            Instr::new(Op::Return, 4, 0, 0, 0),
        ],
    )
}

fn add_nested_yield_mid(b: &mut ProgramBuilder, cu: u32, leaf_fn: u32) -> u32 {
    add_simple_fn(
        b,
        Some(0),
        1,
        1,
        6,
        vec![],
        vec![
            Instr::new(Op::MakeClosure, 0, 0, 0, leaf_fn),
            Instr::new(Op::LoadConst, 1, 0, 0, cu),
            Instr::new(Op::LoadLocal, 2, 0, 0, 0),
            call_ins(3, 0, 1, 2, 1),
            Instr::new(Op::LoadLocal, 0, 0, 0, 0),
            Instr::new(
                Op::Binary,
                4,
                Operand::register(0).0,
                Operand::register(3).0,
                binary_operator::Addition,
            ),
            Instr::new(Op::Return, 4, 0, 0, 0),
        ],
    )
}

pub(super) fn setup_nested_yield_program() -> ResidualProgram {
    let mut b = ProgramBuilder::new(KeyRule::TypedValue, "nested_yield");
    let cu = b.const_undefined();
    b.reserve_function();
    let f_entry = add_nested_yield_entry(&mut b, cu);
    let _mid = add_nested_yield_mid(&mut b, cu, 3);
    let _leaf = build_nested_yield_leaf(&mut b, cu);
    finish_driver_program(b, &[f_entry])
}

fn add_status_yielders(b: &mut ProgramBuilder, cu: u32) -> (u32, u32) {
    let c7 = b.const_exact_int(7);
    let g_yield = load_global(b, 0, "co_yield");
    let f_ret_yield = add_simple_fn(
        b,
        Some(0),
        0,
        0,
        4,
        vec![],
        vec![
            g_yield,
            Instr::new(Op::LoadConst, 1, 0, 0, cu),
            Instr::new(Op::LoadConst, 2, 0, 0, c7),
            call_ins(0 | RETURN_REGISTER, 0, 1, 2, 1),
        ],
    );
    let f_nested = add_simple_fn(
        b,
        Some(0),
        0,
        0,
        3,
        vec![],
        vec![
            Instr::new(Op::MakeClosure, 0, 0, 0, f_ret_yield),
            Instr::new(Op::LoadConst, 1, 0, 0, cu),
            call_ins(0 | RETURN_REGISTER, 0, 1, 2, 0),
        ],
    );
    (f_ret_yield, f_nested)
}

fn add_status_child(b: &mut ProgramBuilder, cu: u32) -> u32 {
    let g_status = load_global(b, 0, "co_status");
    let g_yield = load_global(b, 0, "co_yield");
    add_simple_fn(
        b,
        Some(0),
        1,
        1,
        5,
        vec![],
        vec![
            g_status,
            Instr::new(Op::LoadConst, 1, 0, 0, cu),
            Instr::new(Op::LoadLocal, 2, 0, 0, 0),
            call_ins(3, 0, 1, 2, 1),
            g_yield,
            Instr::new(Op::Move, 2, 3, 0, 0),
            call_ins(0 | RETURN_REGISTER, 0, 1, 2, 1),
        ],
    )
}

fn add_status_parent(b: &mut ProgramBuilder, cu: u32, f_child: u32) -> u32 {
    let g_create = load_global(b, 0, "co_create");
    let g_resume = load_global(b, 0, "co_resume");
    add_simple_fn(
        b,
        Some(0),
        1,
        1,
        6,
        vec![],
        vec![
            g_create,
            Instr::new(Op::LoadConst, 1, 0, 0, cu),
            Instr::new(Op::MakeClosure, 2, 0, 0, f_child),
            call_ins(3, 0, 1, 2, 1),
            g_resume,
            Instr::new(Op::Move, 2, 3, 0, 0),
            Instr::new(Op::LoadLocal, 3, 0, 0, 0),
            call_ins(5, 0, 1, 2, 2),
            Instr::new(Op::Return, 5, 0, 0, 0),
        ],
    )
}

pub(super) fn setup_status_program() -> ResidualProgram {
    let mut b = ProgramBuilder::new(KeyRule::TypedValue, "co_status");
    let cu = b.const_undefined();
    b.reserve_function();
    let (f_ret_yield, f_nested) = add_status_yielders(&mut b, cu);
    let f_child = add_status_child(&mut b, cu);
    let f_parent = add_status_parent(&mut b, cu, f_child);
    finish_driver_program(b, &[f_ret_yield, f_nested, f_parent])
}

fn add_gc_root_fn(b: &mut ProgramBuilder, cu: u32, c_alive: u32) -> u32 {
    let (k_atom, sf_site) = (b.intern("alive"), b.next_cache_site());
    let g_yield = load_global(b, 1, "co_yield");
    let g_ret = load_global(b, 1, "ret_one");
    add_simple_fn(
        b,
        Some(0),
        0,
        1,
        6,
        vec![],
        vec![
            Instr::new(Op::MakeObject, 0, 0, 0, 0),
            Instr::new(Op::LoadConst, 1, 0, 0, c_alive),
            Instr::new(Op::SetField, 1, 0, sf_site, k_atom),
            Instr::new(Op::StoreLocal, 0, 0, 0, 0),
            g_yield,
            Instr::new(Op::LoadConst, 2, 0, 0, cu),
            call_ins(3, 1, 2, 4, 0),
            Instr::new(Op::LoadLocal, 0, 0, 0, 0),
            g_ret,
            call_ins(4, 1, 2, 0, 1),
            Instr::new(Op::Return, 4, 0, 0, 0),
        ],
    )
}

fn add_try_catch_fn(b: &mut ProgramBuilder, cu: u32, c5: u32, c_boom: u32) -> u32 {
    let handler = Handler {
        start: 0,
        end: 6,
        target: 6,
        slot: Some(ThrownValueSlot::Local(0)),
        return_target: None,
        return_slot: None,
        with_depth: 0,
    };
    let g_yield = load_global(b, 0, "co_yield");
    add_simple_fn(
        b,
        Some(0),
        0,
        1,
        5,
        vec![handler],
        vec![
            g_yield,
            Instr::new(Op::LoadConst, 1, 0, 0, cu),
            Instr::new(Op::LoadConst, 2, 0, 0, c5),
            call_ins(3, 0, 1, 2, 1),
            Instr::new(Op::LoadConst, 4, 0, 0, c_boom),
            Instr::new(Op::Throw, 4, 0, 0, 0),
            Instr::new(Op::LoadLocal, 0, 0, 0, 0),
            Instr::new(Op::Return, 0, 0, 0, 0),
        ],
    )
}

fn add_host_boundary_fn(b: &mut ProgramBuilder, cu: u32, c5: u32) -> u32 {
    let g_host = load_global(b, 0, "host_call");
    let g_yield = load_global(b, 2, "co_yield");
    add_simple_fn(
        b,
        Some(0),
        0,
        0,
        5,
        vec![],
        vec![
            g_host,
            Instr::new(Op::LoadConst, 1, 0, 0, cu),
            g_yield,
            Instr::new(Op::LoadConst, 3, 0, 0, c5),
            call_ins(4, 0, 1, 2, 2),
            Instr::new(Op::Return, 4, 0, 0, 0),
        ],
    )
}

pub(super) fn setup_try_boundary_gc_program() -> ResidualProgram {
    let mut b = ProgramBuilder::new(KeyRule::TypedValue, "try_boundary_gc");
    let (cu, c5, c_boom, c_alive) = (
        b.const_undefined(),
        b.const_exact_int(5),
        b.const_str("boom"),
        b.const_exact_int(9001),
    );
    b.reserve_function();
    let f_try = add_try_catch_fn(&mut b, cu, c5, c_boom);
    let f_boundary = add_host_boundary_fn(&mut b, cu, c5);
    let f_gc = add_gc_root_fn(&mut b, cu, c_alive);
    finish_driver_program(b, &[f_try, f_boundary, f_gc])
}
