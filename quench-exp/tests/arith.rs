//! Arithmetic, comparisons, jumps and concatenation, hand-assembled.

mod common;

use common::*;
use ql::op::Op::*;
use ql::value::Value;

/// R0 = R1 op R2 over `x`, `y` (loaded as constants), as text.
fn binop(op: ql::op::Op, x: Value, y: Value) -> String {
    binop_in(&mut vm(), op, x, y)
}

fn binop_in(vm: &mut ql::Vm, op: ql::op::Op, x: Value, y: Value) -> String {
    let p = func(vm, 4, |a, _| {
        let (kx, ky) = (a.k(x), a.k(y));
        a.op(LoadK, 1, kx, 0, 0);
        a.op(LoadK, 2, ky, 0, 0);
        a.op(op, 0, 1, 2, 0);
        a.op(Return1, 0, 0, 0, 0);
    });
    match run(vm, p, &[]) {
        Ok(r) => text(vm, r[0]),
        Err(e) => format!("error: {}", text(vm, e)),
    }
}

fn i(n: i64) -> Value {
    Value::int(n)
}
fn f(x: f64) -> Value {
    Value::float(x)
}

#[test]
fn integer_and_float_arithmetic_follow_lua() {
    let cases: &[(ql::op::Op, Value, Value, &str)] = &[
        (Add, i(2), i(3), "5"),
        (Sub, i(2), i(3), "-1"),
        (Mul, i(6), i(7), "42"),
        (Div, i(7), i(2), "3.5"),
        (Div, i(6), i(2), "3.0"),
        (IDiv, i(-7), i(2), "-4"),
        (Mod, i(-7), i(2), "1"),
        (Mod, i(7), i(-2), "-1"),
        (Mod, f(7.5), f(-2.0), "-0.5"),
        (IDiv, f(3.0), f(0.0), "inf"),
        (Pow, i(2), i(10), "1024.0"),
        (Add, i(1), f(0.5), "1.5"),
        (BAnd, i(12), i(10), "8"),
        (BOr, i(12), i(10), "14"),
        (BXor, i(12), i(10), "6"),
        (Shl, i(1), i(62), "4611686018427387904"),
        (Shr, i(-1), i(60), "15"),
        (Shl, i(1), i(64), "0"),
        (BAnd, f(3.0), i(1), "1"),
        (Add, i(ql::value::INT_MAX), i(1), "140737488355328"),
        (Mul, i(1 << 40), i(1 << 40), "0"),
        (Mod, i(5), i(0), "error: t:3: attempt to perform 'n%%0'"),
        (IDiv, i(5), i(0), "error: t:3: attempt to perform 'n//0'"),
        (Add, i(1), Value::NIL, "error: t:3: attempt to perform arithmetic on a nil value"),
        (BAnd, f(1.5), i(1), "error: t:3: number has no integer representation"),
    ];
    for &(op, x, y, want) in cases {
        assert_eq!(binop(op, x, y), want, "{op:?} {x:?} {y:?}");
    }
}

#[test]
fn big_integers_wrap_at_64_bits() {
    let mut vm = vm();
    let max = vm.int(i64::MAX);
    assert_eq!(binop_in(&mut vm, Add, max, i(1)), "-9223372036854775808");
    assert_eq!(binop_in(&mut vm, Sub, i(0), max), "-9223372036854775807");
    assert_eq!(binop_in(&mut vm, Mul, max, i(1)), "9223372036854775807");
}

#[test]
fn strings_coerce_in_arithmetic_and_numbers_in_concat() {
    let mut vm = vm();
    let (s10, s15) = (vm.string(b"10"), vm.string(b"1.5"));
    assert_eq!(binop_in(&mut vm, Add, s10, i(1)), "11");
    assert_eq!(binop_in(&mut vm, Mul, s15, i(2)), "3.0");
    let p = func(&mut vm, 4, |a, vm| {
        let (ks, kf) = (a.k(vm.string(b"x")), a.k(f(2.0)));
        a.op(LoadK, 0, ks, 0, 0);
        a.op(LoadI, 1, 7, 0, 0);
        a.op(LoadK, 2, kf, 0, 0);
        a.op(Concat, 3, 0, 2, 0);
        a.op(Return1, 3, 0, 0, 0);
    });
    let r = run(&mut vm, p, &[]).unwrap();
    assert_eq!(text(&mut vm, r[0]), "x72.0");
}

/// Runs `cond-jump; LoadI 0 0; Return1; LoadI 0 1; Return1` : 1 when the jump is taken.
fn jumps(op: ql::op::Op, x: Value, y: Value, b_imm: Option<i32>, c: i32) -> i64 {
    jumps_in(&mut vm(), op, x, y, b_imm, c)
}

fn jumps_in(vm: &mut ql::Vm, op: ql::op::Op, x: Value, y: Value, b_imm: Option<i32>, c: i32) -> i64 {
    let p = func(vm, 3, |a, _| {
        let (kx, ky) = (a.k(x), a.k(y));
        a.op(LoadK, 1, kx, 0, 0);
        a.op(LoadK, 2, ky, 0, 0);
        a.op(op, 1, b_imm.unwrap_or(2), c, 2);
        a.op(LoadI, 0, 0, 0, 0);
        a.op(Return1, 0, 0, 0, 0);
        a.op(LoadI, 0, 1, 0, 0);
        a.op(Return1, 0, 0, 0, 0);
    });
    run(vm, p, &[]).unwrap()[0].as_int()
}

#[test]
fn conditional_jumps_compare_exactly() {
    assert_eq!(jumps(Jlt, i(1), i(2), None, 0), 1);
    assert_eq!(jumps(Jlt, i(1), i(2), None, 1), 0);
    assert_eq!(jumps(Jlt, i(2), f(1.5), None, 0), 0);
    assert_eq!(jumps(Jle, f(2.0), i(2), None, 0), 1);
    assert_eq!(jumps(Jeq, i(2), f(2.0), None, 0), 1);
    assert_eq!(jumps(Jeq, f(f64::NAN), f(f64::NAN), None, 0), 0);
    assert_eq!(jumps(JltI, i(-3), i(0), Some(-2), 0), 1);
    assert_eq!(jumps(JgtI, f(0.5), i(0), Some(0), 0), 1);
    assert_eq!(jumps(JgeI, i(0), i(0), Some(1), 0), 0);
    assert_eq!(jumps(JleI, i(5), i(0), Some(5), 0), 1);
    assert_eq!(jumps(JeqI, f(3.0), i(0), Some(3), 0), 1);
    let mut vm = vm();
    let (a, b) = (vm.string(b"abc"), vm.string(b"abd"));
    assert_eq!(jumps_in(&mut vm, Jlt, a, b, None, 0), 1);
    let big = vm.int(i64::MAX);
    assert_eq!(jumps_in(&mut vm, Jlt, f(9.3e18), big, None, 0), 0);
    assert_eq!(jumps_in(&mut vm, Jlt, big, f(9.3e18), None, 0), 1);
}

#[test]
fn comparing_unlike_values_raises() {
    let mut vm = vm();
    let p = func(&mut vm, 3, |a, _| {
        a.op(LoadI, 1, 1, 0, 0);
        a.op(LoadNil, 2, 0, 0, 0);
        a.op(Jlt, 1, 2, 0, 0);
        a.op(Return0, 0, 0, 0, 0);
    });
    let e = run(&mut vm, p, &[]).unwrap_err();
    assert_eq!(text(&mut vm, e), "t:3: attempt to compare number with nil");
}

#[test]
fn unary_ops_and_tests() {
    let mut vm = vm();
    let p = func(&mut vm, 6, |a, _| {
        a.op(LoadI, 0, 5, 0, 0);
        a.op(Unm, 1, 0, 0, 0);
        a.op(BNot, 2, 0, 0, 0);
        a.op(Not, 3, 0, 0, 0);
        a.op(LoadNil, 4, 0, 0, 0);
        a.op(TestSet, 5, 4, 1, 1);
        a.op(Return, 1, 6, 0, 0);
        a.op(LoadI, 5, 9, 0, 0);
        a.op(Return, 1, 6, 0, 0);
    });
    let r = run(&mut vm, p, &[]).unwrap();
    let s: Vec<String> = r.iter().map(|&v| text(&mut vm, v)).collect();
    assert_eq!(s, ["-5", "-6", "false", "nil", "9"]);
}
