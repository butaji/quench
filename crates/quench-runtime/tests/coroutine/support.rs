//! Host callbacks, `TestHost`, and bytecode helpers for `tests/coroutine.rs`.

use quench_runtime::bytecode::{
    FunctionDraft, Handler, ImmediateLayout, Instr, Op, Operand, ProgramBuilder, RETURN_REGISTER,
    ResidualProgram,
};
use quench_runtime::vm::operations::binary_operator;
use quench_runtime::{
    CoroutineResume, CoroutineStatus, ExecutionMode, Host, HostFunction, NativeContext, RootId,
    RootedError, Runtime,
};
use std::cell::RefCell;
use std::rc::Rc;

pub const PTC_DEPTH: i64 = 100_000;
pub const STATUS_NORMAL: i64 = 2;

type DriverFn = fn(&mut NativeContext<'_>, &[RootId]) -> Result<(), RootedError>;

#[derive(Default)]
pub struct HostState {
    pub pending_program: RefCell<Option<ResidualProgram>>,
    pub driver: RefCell<Option<DriverFn>>,
}

pub struct TestHost {
    state: Rc<HostState>,
}

impl TestHost {
    pub fn new(driver: DriverFn, pending: Option<ResidualProgram>) -> Self {
        Self {
            state: Rc::new(HostState {
                pending_program: RefCell::new(pending),
                driver: RefCell::new(Some(driver)),
            }),
        }
    }
}

pub const GLOBAL_HOST_FNS: &[HostFunction] = &[
    HostFunction { name: "co_create", length: 1, global: Some("co_create"), call: host_co_create },
    HostFunction { name: "co_resume", length: 1, global: Some("co_resume"), call: host_co_resume },
    HostFunction { name: "co_yield", length: 0, global: Some("co_yield"), call: host_co_yield },
    HostFunction { name: "co_status", length: 1, global: Some("co_status"), call: host_co_status },
    HostFunction { name: "ret_three", length: 3, global: Some("ret_three"), call: host_ret_three },
    HostFunction { name: "ret_zero", length: 0, global: Some("ret_zero"), call: host_ret_zero },
    HostFunction { name: "ret_one", length: 1, global: Some("ret_one"), call: host_ret_one },
    HostFunction { name: "take_extra_packed", length: 1, global: Some("take_extra_packed"), call: host_take_extra_packed },
    HostFunction { name: "host_call", length: 1, global: Some("host_call"), call: host_call_through_host },
    HostFunction { name: "run_driver", length: 0, global: Some("run_driver"), call: host_run_driver },
];

impl Host for TestHost {
    fn write_line(&mut self, _text: &str) {}
    fn clock_millis(&mut self) -> f64 {
        0.0
    }
    fn proper_tail_calls(&self) -> bool {
        true
    }
    fn functions(&self) -> &[HostFunction] {
        GLOBAL_HOST_FNS
    }
}

pub fn take_pending_program(cx: &mut NativeContext<'_>) -> ResidualProgram {
    cx.host_as::<TestHost>()
        .state
        .pending_program
        .borrow_mut()
        .take()
        .expect("pending program")
}

fn host_co_create(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let target = args.first().copied().unwrap_or_else(|| cx.undefined());
    cx.create_coroutine(target)
}

fn host_co_resume(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let co = args.first().copied().unwrap_or_else(|| cx.undefined());
    let rest = if args.len() > 1 { &args[1..] } else { &[] };
    match cx.resume_coroutine(co, rest)? {
        CoroutineResume::Yielded(vals) | CoroutineResume::Returned(vals) => cx.return_multiple(&vals),
    }
}

fn host_co_yield(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    cx.yield_coroutine(args)
}

fn host_co_status(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let co = args.first().copied().unwrap_or_else(|| cx.undefined());
    let code = match cx.coroutine_status(co)? {
        CoroutineStatus::Suspended => 0,
        CoroutineStatus::Running => 1,
        CoroutineStatus::Normal => STATUS_NORMAL,
        CoroutineStatus::Dead => 3,
    };
    Ok(cx.exact_int64(code))
}

fn host_ret_three(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    cx.return_multiple(args)
}

fn host_ret_zero(cx: &mut NativeContext<'_>, _this: RootId, _args: &[RootId]) -> Result<RootId, RootedError> {
    cx.return_multiple(&[])
}

fn host_ret_one(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    Ok(args.first().copied().unwrap_or_else(|| cx.undefined()))
}

fn host_take_extra_packed(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let first = args.first().copied().unwrap_or_else(|| cx.undefined());
    let extra = cx.take_extra_returns();
    let obj = cx.create_indexed_table(1 + extra.len(), true);
    let idx1 = cx.exact_int64(1);
    cx.raw_set(obj, idx1, first)?;
    for (pos, &val) in extra.iter().enumerate() {
        let idx = cx.exact_int64((pos + 2) as i64);
        cx.raw_set(obj, idx, val)?;
    }
    Ok(obj)
}

fn host_call_through_host(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let target = args[0];
    let undef = cx.undefined();
    cx.call_rooted(target, undef, &args[1..])
}

fn host_run_driver(cx: &mut NativeContext<'_>, _this: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let driver = cx.host_as::<TestHost>().state.driver.borrow_mut().take().expect("driver set");
    driver(cx, args)?;
    Ok(cx.undefined())
}

pub fn call_ins(dst: u16, callee: u16, this: u16, base: u16, count: u16) -> Instr {
    Instr::new(Op::Call, dst, callee, this, ImmediateLayout::call_immediate(base, count, false, false))
}

pub fn load_global(b: &mut ProgramBuilder, dst: u16, name: &str) -> Instr {
    let atom = b.intern(name);
    let site = b.next_cache_site();
    Instr::new(Op::LoadName, dst, 0, site, atom)
}

pub fn add_simple_fn(
    b: &mut ProgramBuilder,
    parent: Option<u32>,
    params: u16,
    locals: u16,
    registers: u16,
    handlers: Vec<Handler>,
    code: Vec<Instr>,
) -> u32 {
    b.add_function(FunctionDraft {
        parent,
        params,
        locals,
        registers,
        strict: true,
        handlers,
        code,
        ..Default::default()
    })
}

pub fn finish_driver_program(mut b: ProgramBuilder, closure_fns: &[u32]) -> ResidualProgram {
    let cu = b.const_undefined();
    let mut code = vec![load_global(&mut b, 0, "run_driver"), Instr::new(Op::LoadConst, 1, 0, 0, cu)];
    for (idx, &fid) in closure_fns.iter().enumerate() {
        code.push(Instr::new(Op::MakeClosure, (2 + idx) as u16, 0, 0, fid));
    }
    code.push(call_ins(0 | RETURN_REGISTER, 0, 1, 2, closure_fns.len() as u16));
    let regs = (2 + closure_fns.len()).max(2) as u16;
    b.define_function(0, FunctionDraft { registers: regs, strict: true, code, ..Default::default() });
    b.build()
}

pub fn build_countdown_body(b: &mut ProgramBuilder, target_global: &str, base_result: i64) -> Vec<Instr> {
    let (cu, c0, c1, c_done) = (b.const_undefined(), b.const_exact_int(0), b.const_exact_int(1), b.const_exact_int(base_result));
    vec![
        Instr::new(Op::LoadLocal, 0, 0, 0, 0),
        Instr::new(Op::LoadConst, 1, 0, 0, c0),
        Instr::new(Op::Binary, 2, Operand::register(0).0, Operand::register(1).0, binary_operator::LessEqualThan),
        Instr::new(Op::JumpFalse, 2, 0, 0, 6),
        Instr::new(Op::LoadConst, 3, 0, 0, c_done),
        Instr::new(Op::Return, 3, 0, 0, 0),
        load_global(b, 2, target_global),
        Instr::new(Op::LoadConst, 3, 0, 0, cu),
        Instr::new(Op::LoadConst, 1, 0, 0, c1),
        Instr::new(Op::Binary, 4, Operand::register(0).0, Operand::register(1).0, binary_operator::Subtraction),
        call_ins(0 | RETURN_REGISTER, 2, 3, 4, 1),
    ]
}

pub fn run_bare_driver(program: ResidualProgram, pending: Option<ResidualProgram>, driver: DriverFn) {
    let mut rt = Runtime::new_bare(TestHost::new(driver, pending));
    rt.set_execution_mode(ExecutionMode::Interpreted);
    rt.execute_bare(&program).expect("bare driver execution failed");
}

pub fn ints(cx: &mut NativeContext<'_>, vals: &[RootId]) -> Vec<Option<i64>> {
    vals.iter().map(|&v| cx.from_exact_int64(v)).collect()
}
