//! Integration tests for runtime `exact_int64` arithmetic, shifts, and equality operations.

extern crate quench_layers;

use quench_runtime::bytecode::{
    FunctionDraft, ImmediateLayout, Instr, KeyRule, Op, Operand, ProgramBuilder, RETURN_REGISTER,
    ResidualProgram,
};
use quench_runtime::vm::operations::{
    BINARY_OP_FLOAT_DIV, BINARY_OP_FLOOR_DIVIDE, BINARY_OP_FLOOR_REMAINDER, BINARY_OP_INT64_SHL,
    BINARY_OP_INT64_SHR, BINARY_OP_VALUE_EQUAL,
};
use quench_runtime::{
    ExecutionMode, Host, HostFunction, NativeContext, RootId, RootedError, Runtime, ValueType,
};

const EXACT_53_SHIFT: u32 = 53;
const SHIFT_63: i64 = 63;
const SHIFT_64: i64 = 64;
const NEG_FIVE: i64 = -5;
const POS_FIVE: i64 = 5;
const NEG_THREE: i64 = -3;
const POS_TWO: i64 = 2;
const NEG_TWO: i64 = -2;
const POS_TEN: i64 = 10;
const FLOAT_THREE: f64 = 3.0;
const FLOAT_FIVE: f64 = 5.0;
const IDX_FDIV: usize = 0;
const IDX_FREM: usize = 1;
const IDX_DIV: usize = 2;
const IDX_SHL: usize = 3;
const IDX_SHR: usize = 4;
const IDX_EQ: usize = 5;
const FN_PARAMS: u16 = 2;
const FN_REGS: u16 = 3;
const ARG_REG_BASE: u16 = 2;
const OP_COUNT: usize = 6;
const RUNNER_REGS: u16 = 8;

struct ExactIntHost;

impl Host for ExactIntHost {
    fn write_line(&mut self, _text: &str) {}
    fn clock_millis(&mut self) -> f64 {
        0.0
    }
    fn functions(&self) -> &[HostFunction] {
        const FNS: &[HostFunction] = &[HostFunction {
            name: "run_exact",
            length: 0,
            global: Some("run_exact"),
            call: host_run_exact,
        }];
        FNS
    }
}

fn add_bin_fn(b: &mut ProgramBuilder, op: u32) -> u32 {
    b.add_function(FunctionDraft {
        parent: Some(0),
        params: FN_PARAMS,
        locals: FN_PARAMS,
        registers: FN_REGS,
        strict: true,
        code: vec![
            Instr::new(Op::LoadLocal, 0, 0, 0, 0),
            Instr::new(Op::LoadLocal, 1, 0, 0, 1),
            Instr::new(
                Op::Binary,
                2,
                Operand::register(0).0,
                Operand::register(1).0,
                op,
            ),
            Instr::new(Op::Return, 2, 0, 0, 0),
        ],
        ..Default::default()
    })
}

fn build_exact_int_program() -> ResidualProgram {
    let mut b = ProgramBuilder::new(KeyRule::TypedValue, "exact_int");
    b.reserve_function();
    let ops = [
        BINARY_OP_FLOOR_DIVIDE,
        BINARY_OP_FLOOR_REMAINDER,
        BINARY_OP_FLOAT_DIV,
        BINARY_OP_INT64_SHL,
        BINARY_OP_INT64_SHR,
        BINARY_OP_VALUE_EQUAL,
    ];
    let fids: Vec<u32> = ops.into_iter().map(|op| add_bin_fn(&mut b, op)).collect();
    let code = runner_code(&mut b, &fids);
    b.define_function(
        0,
        FunctionDraft {
            registers: RUNNER_REGS,
            strict: true,
            code,
            ..Default::default()
        },
    );
    b.build()
}

/// The runner's code: call `run_exact` with `undefined` and a closure per binary operator.
fn runner_code(b: &mut ProgramBuilder, fids: &[u32]) -> Vec<Instr> {
    let atom = b.intern("run_exact");
    let site = b.next_cache_site();
    let cu = b.const_undefined();
    let mut code = vec![
        Instr::new(Op::LoadName, 0, 0, site, atom),
        Instr::new(Op::LoadConst, 1, 0, 0, cu),
    ];
    for (idx, &fid) in fids.iter().enumerate() {
        code.push(Instr::new(
            Op::MakeClosure,
            ARG_REG_BASE + idx as u16,
            0,
            0,
            fid,
        ));
    }
    code.push(Instr::new(
        Op::Call,
        RETURN_REGISTER,
        0,
        1,
        ImmediateLayout::call_immediate(ARG_REG_BASE, OP_COUNT as u16, false, false),
    ));
    code
}

fn call_bin(
    cx: &mut NativeContext<'_>,
    f: RootId,
    l: RootId,
    r: RootId,
) -> Result<RootId, RootedError> {
    let u = cx.undefined();
    cx.call_rooted(f, u, &[l, r])
}

fn call_int(
    cx: &mut NativeContext<'_>,
    f: RootId,
    l: RootId,
    r: RootId,
) -> Result<Option<i64>, RootedError> {
    let v = call_bin(cx, f, l, r)?;
    Ok(cx.from_exact_int64(v))
}

fn call_bool(
    cx: &mut NativeContext<'_>,
    f: RootId,
    l: RootId,
    r: RootId,
) -> Result<bool, RootedError> {
    let v = call_bin(cx, f, l, r)?;
    assert_eq!(cx.value_type_rooted(v), Some(ValueType::Boolean));
    cx.truthy_rooted(v)
}

fn check_floor_and_float_div(
    cx: &mut NativeContext<'_>,
    fns: &[RootId],
) -> Result<(), RootedError> {
    let (m5, p5, p2, m2, z) = (
        cx.exact_int64(NEG_FIVE),
        cx.exact_int64(POS_FIVE),
        cx.exact_int64(POS_TWO),
        cx.exact_int64(NEG_TWO),
        cx.exact_int64(0),
    );
    let (min_v, m1, p10) = (
        cx.exact_int64(i64::MIN),
        cx.exact_int64(-1),
        cx.exact_int64(POS_TEN),
    );
    assert_eq!(call_int(cx, fns[IDX_FDIV], m5, p2)?, Some(NEG_THREE));
    assert_eq!(call_int(cx, fns[IDX_FDIV], p5, m2)?, Some(NEG_THREE));
    assert!(call_bin(cx, fns[IDX_FDIV], p5, z).is_err());
    assert_eq!(call_int(cx, fns[IDX_FDIV], min_v, m1)?, Some(i64::MIN));
    assert_eq!(call_int(cx, fns[IDX_FREM], m5, p2)?, Some(1));
    assert_eq!(call_int(cx, fns[IDX_FREM], p5, m2)?, Some(-1));
    let fdiv = call_bin(cx, fns[IDX_DIV], p10, p2)?;
    assert!(!cx.is_exact_integer(fdiv));
    assert_eq!(cx.to_number(fdiv)?, FLOAT_FIVE);
    Ok(())
}

fn check_shifts_and_equality(
    cx: &mut NativeContext<'_>,
    fns: &[RootId],
) -> Result<(), RootedError> {
    let (one, m1, min_v) = (
        cx.exact_int64(1),
        cx.exact_int64(-1),
        cx.exact_int64(i64::MIN),
    );
    let (s63, s64) = (cx.exact_int64(SHIFT_63), cx.exact_int64(SHIFT_64));
    assert_eq!(call_int(cx, fns[IDX_SHL], one, s63)?, Some(i64::MIN));
    assert_eq!(call_int(cx, fns[IDX_SHR], min_v, s63)?, Some(1));
    assert_eq!(call_int(cx, fns[IDX_SHL], m1, s64)?, Some(0));
    let pow53 = 1_i64 << EXACT_53_SHIFT;
    let (big, big_pow, f_pow) = (
        cx.exact_int64(pow53 + 1),
        cx.exact_int64(pow53),
        cx.float64(pow53 as f64),
    );
    let (i3, f3, nan) = (
        cx.exact_int64(FLOAT_THREE as i64),
        cx.float64(FLOAT_THREE),
        cx.float64(f64::NAN),
    );
    assert!(!call_bool(cx, fns[IDX_EQ], big, f_pow)?);
    assert!(call_bool(cx, fns[IDX_EQ], big_pow, f_pow)?);
    assert!(call_bool(cx, fns[IDX_EQ], i3, f3)?);
    assert!(!call_bool(cx, fns[IDX_EQ], nan, nan)?);
    Ok(())
}

fn host_run_exact(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    check_floor_and_float_div(cx, args)?;
    check_shifts_and_equality(cx, args)?;
    Ok(cx.undefined())
}

#[test]
fn exact_int64_runtime_binary_ops_end_to_end() {
    let program = build_exact_int_program();
    let mut rt = Runtime::new_bare(ExactIntHost);
    rt.set_execution_mode(ExecutionMode::Interpreted);
    rt.execute_bare(&program)
        .expect("exact_int runtime suite failed");
}

#[test]
fn builder_shares_liveness_for_entry_and_nested_functions() {
    let program = build_exact_int_program();
    for function in 0..=OP_COUNT as u32 {
        let masks = program.shared_register_root_masks(function).unwrap();
        let again = program.shared_register_root_masks(function).unwrap();
        assert!(std::rc::Rc::ptr_eq(masks, again));
        if function != 0 {
            assert!(masks.is_live(2, 0) && masks.is_live(2, 1));
            assert!(!masks.is_live(2, 2));
            assert!(masks.is_live(3, 2));
        }
    }
}
