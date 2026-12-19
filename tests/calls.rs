//! Calls, returns, varargs, tail calls, closures and upvalues, errors, hand-assembled.

mod common;

use common::*;
use ql::asm::Asm;
use ql::op::Op::*;
use ql::proto::Proto;
use ql::value::Value;

/// `function(a, b) return a + b, a * b end`
fn sum_prod() -> Box<Proto> {
    let mut f = Asm::new("sp", 4).params(2, false);
    f.op(Add, 2, 0, 1, 0);
    f.op(Mul, 3, 0, 1, 0);
    f.op(Return, 2, 3, 0, 0);
    f.build()
}

#[test]
fn multiple_results_flow_through_open_calls() {
    let mut vm = vm();
    let p = func(&mut vm, 6, |a, _| {
        let sp = a.proto(sum_prod());
        a.op(Closure, 0, sp, 0, 0);
        a.op(LoadI, 1, 3, 0, 0);
        a.op(LoadI, 2, 4, 0, 0);
        a.op(Call, 0, 3, 0, 0);
        a.op(Return, 0, 0, 0, 0);
    });
    assert_eq!(ints(&run(&mut vm, p, &[]).unwrap()), [7, 12]);
}

#[test]
fn results_are_truncated_and_padded() {
    let mut vm = vm();
    let p = func(&mut vm, 6, |a, _| {
        let sp = a.proto(sum_prod());
        a.op(Closure, 0, sp, 0, 0);
        a.op(LoadI, 1, 3, 0, 0);
        a.op(LoadI, 2, 4, 0, 0);
        a.op(Call, 0, 3, 4, 0);
        a.op(Return, 0, 4, 0, 0);
    });
    let r = run(&mut vm, p, &[]).unwrap();
    assert_eq!((r[0].as_int(), r[1].as_int(), r[2].is_nil()), (7, 12, true));
}

#[test]
fn varargs_pass_through() {
    let mut vm = vm();
    let mut f = Asm::new("va", 4).params(1, true);
    f.op(VarArg, 1, 0, 0, 0);
    f.op(Return, 0, 0, 0, 0);
    let p = func(&mut vm, 6, |a, _| {
        let va = a.proto(f.build());
        a.op(Closure, 0, va, 0, 0);
        for r in 1..=4 {
            a.op(LoadI, r, r * 10, 0, 0);
        }
        a.op(Call, 0, 5, 0, 0);
        a.op(Return, 0, 0, 0, 0);
    });
    assert_eq!(ints(&run(&mut vm, p, &[]).unwrap()), [10, 20, 30, 40]);
    let mut g = Asm::new("va2", 4).params(0, true);
    g.op(VarArg, 0, 0, 3, 0);
    g.op(Return, 0, 3, 0, 0);
    let p = g.build();
    let r = run(&mut vm, p, &[Value::int(5)]).unwrap();
    assert_eq!((r[0].as_int(), r[1].is_nil()), (5, true));
}

/// `function sum(n, acc) if n == 0 then return acc end return sum(n - 1, acc + n) end`
fn tail_sum(vm: &mut ql::Vm) -> Box<Proto> {
    let mut f = Asm::new("sum", 6).params(2, false);
    let (k, s) = global(&mut f, vm, "sum");
    f.op(JeqI, 0, 0, 1, 1);
    f.op(Return1, 1, 0, 0, 0);
    f.op(GetGlobal, 2, k, 0, s);
    f.op(AddI, 3, 0, -1, 0);
    f.op(Add, 4, 1, 0, 0);
    f.op(TailCall, 2, 3, 0, 0);
    f.build()
}

#[test]
fn tail_calls_run_in_constant_frames() {
    let mut vm = vm();
    let p = func(&mut vm, 4, |a, vm| {
        let ts = a.proto(tail_sum(vm));
        let (k, s) = global(a, vm, "sum");
        a.op(Closure, 0, ts, 0, 0);
        a.op(SetGlobal, 0, k, 0, s);
        let kn = a.k(Value::int(1_000_000));
        a.op(LoadK, 1, kn, 0, 0);
        a.op(LoadI, 2, 0, 0, 0);
        a.op(TailCall, 0, 3, 0, 0);
    });
    assert_eq!(ints(&run(&mut vm, p, &[]).unwrap()), [500_000_500_000]);
}

/// `function fib(n) if n < 2 then return n end return fib(n-1) + fib(n-2) end`
fn fib(vm: &mut ql::Vm) -> Box<Proto> {
    let mut f = Asm::new("fib", 5).params(1, false);
    let (k, s) = global(&mut f, vm, "fib");
    f.op(JltI, 0, 2, 1, 1);
    f.op(Return1, 0, 0, 0, 0);
    f.op(GetGlobal, 1, k, 0, s);
    f.op(AddI, 2, 0, -1, 0);
    f.op(Call, 1, 2, 2, 0);
    f.op(GetGlobal, 2, k, 0, s);
    f.op(AddI, 3, 0, -2, 0);
    f.op(Call, 2, 2, 2, 0);
    f.op(Add, 1, 1, 2, 0);
    f.op(Return1, 1, 0, 0, 0);
    f.build()
}

#[test]
fn recursion() {
    let mut vm = vm();
    let p = func(&mut vm, 3, |a, vm| {
        let fp = a.proto(fib(vm));
        let (k, s) = global(a, vm, "fib");
        a.op(Closure, 0, fp, 0, 0);
        a.op(SetGlobal, 0, k, 0, s);
        a.op(LoadI, 1, 20, 0, 0);
        a.op(Call, 0, 2, 2, 0);
        a.op(Return1, 0, 0, 0, 0);
    });
    assert_eq!(ints(&run(&mut vm, p, &[]).unwrap()), [6765]);
}

/// `function() local c = 0; return function() c = c + 1; return c end end`
fn counter() -> Box<Proto> {
    let mut inc = Asm::new("inc", 2).upval(true, 0);
    inc.op(GetUpval, 0, 0, 0, 0);
    inc.op(AddI, 0, 0, 1, 0);
    inc.op(SetUpval, 0, 0, 0, 0);
    inc.op(Return1, 0, 0, 0, 0);
    let mut mk = Asm::new("mk", 2);
    let i = mk.proto(inc.build());
    mk.op(LoadI, 0, 0, 0, 0);
    mk.op(Closure, 1, i, 0, 0);
    mk.op(Return1, 1, 0, 0, 0);
    mk.build()
}

#[test]
fn closures_keep_their_upvalues_after_return() {
    let mut vm = vm();
    let p = func(&mut vm, 6, |a, _| {
        let mk = a.proto(counter());
        a.op(Closure, 0, mk, 0, 0);
        a.op(Move, 1, 0, 0, 0);
        a.op(Call, 1, 1, 2, 0);
        a.op(Move, 2, 0, 0, 0);
        a.op(Call, 2, 1, 2, 0);
        for r in [3, 4] {
            a.op(Move, r, 1, 0, 0);
            a.op(Call, r, 1, 2, 0);
        }
        a.op(Move, 5, 2, 0, 0);
        a.op(Call, 5, 1, 2, 0);
        a.op(Return, 3, 4, 0, 0);
    });
    assert_eq!(ints(&run(&mut vm, p, &[]).unwrap()), [1, 2, 1]);
}

#[test]
fn loop_closures_capture_fresh_variables() {
    let mut vm = vm();
    let mut get = Asm::new("get", 1).upval(true, 4);
    get.op(GetUpval, 0, 0, 0, 0);
    get.op(Return1, 0, 0, 0, 0);
    let p = func(&mut vm, 8, |a, _| {
        let g = a.proto(get.build());
        a.op(NewTable, 0, 3, 0, 0);
        a.op(LoadI, 1, 1, 0, 0);
        a.op(LoadI, 2, 3, 0, 0);
        a.op(LoadI, 3, 1, 0, 0);
        let prep = a.op(ForPrep, 1, 0, 0, 0);
        let top = a.here();
        a.op(Closure, 5, g, 0, 0);
        a.op(SetIndex, 0, 4, 5, 0);
        a.op(Close, 4, 0, 0, 0);
        let back = a.op(ForLoop, 1, 0, 0, 0);
        a.patch(back, top);
        a.patch(prep, a.here());
        for r in 1..=3 {
            a.op(GetIndexI, r + 1, 0, r, 0);
            a.op(Call, r + 1, 1, 2, 0);
        }
        a.op(Return, 2, 4, 0, 0);
    });
    assert_eq!(ints(&run(&mut vm, p, &[]).unwrap()), [1, 2, 3]);
}

#[test]
fn errors_unwind_to_pcall_and_carry_positions() {
    let mut vm = vm();
    let mut bad = Asm::new("bad", 2);
    bad.op(LoadNil, 0, 0, 0, 0);
    bad.op(AddI, 1, 0, 1, 0);
    bad.op(Return1, 1, 0, 0, 0);
    let p = func(&mut vm, 6, |a, vm| {
        let b = a.proto(bad.build());
        let (k, s) = global(a, vm, "pcall");
        a.op(GetGlobal, 0, k, 0, s);
        a.op(Closure, 1, b, 0, 0);
        a.op(Call, 0, 2, 3, 0);
        a.op(LoadI, 2, 42, 0, 0);
        a.op(Return, 0, 4, 0, 0);
    });
    let r = run(&mut vm, p, &[]).unwrap();
    assert_eq!(r[0], Value::FALSE);
    assert_eq!(text(&mut vm, r[1]), "bad:2: attempt to perform arithmetic on a nil value");
    assert_eq!(r[2].as_int(), 42);
}

#[test]
fn natives_and_call_metamethods() {
    let mut vm = vm();
    let mut h = Asm::new("h", 3).params(2, false);
    h.op(Add, 2, 1, 1, 0);
    h.op(Return1, 2, 0, 0, 0);
    let p = func(&mut vm, 6, |a, vm| {
        let hp = a.proto(h.build());
        let (ke, se) = global(a, vm, "echo");
        let (ks, ss) = global(a, vm, "setmetatable");
        let kc = a.k(vm.string(b"__call"));
        let s = a.site();
        a.op(GetGlobal, 0, ke, 0, se);
        a.op(LoadI, 1, 5, 0, 0);
        a.op(LoadI, 2, 6, 0, 0);
        a.op(Call, 0, 3, 3, 0);
        a.op(GetGlobal, 2, ks, 0, ss);
        a.op(NewTable, 3, 0, 0, 0);
        a.op(NewTable, 4, 0, 1, 0);
        a.op(Closure, 5, hp, 0, 0);
        a.op(SetField, 4, kc, 5, s);
        a.op(Call, 2, 3, 2, 0);
        a.op(LoadI, 3, 21, 0, 0);
        a.op(Call, 2, 2, 2, 0);
        a.op(Return, 0, 4, 0, 0);
    });
    assert_eq!(ints(&run(&mut vm, p, &[]).unwrap()), [5, 6, 42]);
}

#[test]
fn calling_nil_raises() {
    let mut vm = vm();
    let p = func(&mut vm, 2, |a, _| {
        a.op(LoadNil, 0, 0, 0, 0);
        a.op(Call, 0, 1, 1, 0);
        a.op(Return0, 0, 0, 0, 0);
    });
    let e = run(&mut vm, p, &[]).unwrap_err();
    assert_eq!(text(&mut vm, e), "t:2: attempt to call a nil value");
}
