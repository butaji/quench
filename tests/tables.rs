//! Tables, shapes and inline caches, metamethods, iteration and collection, hand-assembled.

mod common;

use common::*;
use ql::asm::Asm;
use ql::op::Op::*;
use ql::proto::Proto;
use ql::value::Value;

#[test]
fn array_hash_and_border() {
    let mut vm = vm();
    let p = func(&mut vm, 8, |a, vm| {
        let (kf, ks) = (a.k(Value::float(2.0)), a.k(vm.string(b"k")));
        a.op(NewTable, 0, 0, 0, 0);
        for r in 1..=3 {
            a.op(LoadI, r, r * 10, 0, 0);
        }
        a.op(SetList, 0, 3, 0, 0);
        a.op(SetIndexI, 0, 5, 1, 0);
        a.op(Len, 4, 0, 0, 0);
        a.op(SetIndexI, 0, 4, 2, 0);
        a.op(Len, 5, 0, 0, 0);
        a.op(LoadK, 6, kf, 0, 0);
        a.op(GetIndex, 6, 0, 6, 0);
        a.op(LoadK, 7, ks, 0, 0);
        a.op(SetIndex, 0, 7, 1, 0);
        a.op(GetIndex, 7, 0, 7, 0);
        a.op(Return, 4, 5, 0, 0);
    });
    assert_eq!(ints(&run(&mut vm, p, &[]).unwrap()), [3, 5, 20, 10]);
}

/// `function(o) return o.x end` with one site.
fn getx(vm: &mut ql::Vm) -> Box<Proto> {
    let mut f = Asm::new("getx", 2).params(1, false);
    let (k, s) = (f.k(vm.string(b"x")), f.site());
    f.op(GetField, 1, 0, k, s);
    f.op(Return1, 1, 0, 0, 0);
    f.build()
}

#[test]
fn one_site_serves_several_shapes() {
    let mut vm = vm();
    let p = func(&mut vm, 12, |a, vm| {
        let g = a.proto(getx(vm));
        let (kx, ky) = (a.k(vm.string(b"x")), a.k(vm.string(b"y")));
        let s: Vec<i32> = (0..3).map(|_| a.site()).collect();
        a.op(Closure, 0, g, 0, 0);
        a.op(NewTable, 1, 0, 1, 0);
        a.op(LoadI, 2, 1, 0, 0);
        a.op(SetField, 1, kx, 2, s[0]);
        a.op(NewTable, 3, 0, 2, 0);
        a.op(SetField, 3, ky, 2, s[1]);
        a.op(LoadI, 2, 2, 0, 0);
        a.op(SetField, 3, kx, 2, s[2]);
        for (r, t) in [(6, 1), (8, 3), (10, 1)] {
            a.op(Move, r, 0, 0, 0);
            a.op(Move, r + 1, t, 0, 0);
            a.op(Call, r, 2, 2, 0);
            a.op(Move, r / 2 - 1, r, 0, 0);
        }
        a.op(Return, 2, 4, 0, 0);
    });
    assert_eq!(ints(&run(&mut vm, p, &[]).unwrap()), [1, 2, 1]);
}

/// Builds `Class = {m = f1}; obj = setmetatable({}, {__index = Class})`, calls obj:m() through
/// one SelfMethod site, redefines Class.m = f2 and calls again through the same site.
#[test]
fn method_caches_follow_redefinition() {
    let mut vm = vm();
    let ret = |n: i32| {
        let mut f = Asm::new("m", 2).params(1, false);
        f.op(LoadI, 1, n, 0, 0);
        f.op(Return1, 1, 0, 0, 0);
        f.build()
    };
    let p = func(&mut vm, 8, |a, vm| {
        let (f1, f2) = (a.proto(ret(1)), a.proto(ret(2)));
        let (km, ki) = (a.k(vm.string(b"m")), a.k(vm.string(b"__index")));
        let (ksm, ssm) = global(a, vm, "setmetatable");
        let s: Vec<i32> = (0..4).map(|_| a.site()).collect();
        a.op(NewTable, 0, 0, 1, 0);
        a.op(Closure, 1, f1, 0, 0);
        a.op(SetField, 0, km, 1, s[0]);
        a.op(GetGlobal, 1, ksm, 0, ssm);
        a.op(NewTable, 2, 0, 0, 0);
        a.op(NewTable, 3, 0, 1, 0);
        a.op(SetField, 3, ki, 0, s[1]);
        a.op(Call, 1, 3, 2, 0);
        let call_m = a.here();
        a.op(SelfMethod, 2, 1, km, s[2]);
        a.op(Call, 2, 2, 2, 0);
        a.op(Move, 6, 2, 0, 0);
        a.op(SelfMethod, 2, 1, km, s[2]);
        a.op(Call, 2, 2, 2, 0);
        a.op(Move, 7, 2, 0, 0);
        a.op(Closure, 4, f2, 0, 0);
        a.op(SetField, 0, km, 4, s[3]);
        let _ = call_m;
        a.op(SelfMethod, 2, 1, km, s[2]);
        a.op(Call, 2, 2, 2, 0);
        a.op(Move, 5, 2, 0, 0);
        a.op(Move, 4, 6, 0, 0);
        a.op(Move, 6, 5, 0, 0);
        a.op(Move, 5, 7, 0, 0);
        a.op(Return, 4, 4, 0, 0);
    });
    assert_eq!(ints(&run(&mut vm, p, &[]).unwrap()), [1, 1, 2]);
}

#[test]
fn index_and_newindex_functions() {
    let mut vm = vm();
    let mut idx = Asm::new("idx", 3).params(2, false);
    idx.op(AddI, 2, 1, 100, 0);
    idx.op(Return1, 2, 0, 0, 0);
    let mut nidx = Asm::new("nidx", 4).params(3, false);
    nidx.op(Add, 3, 2, 2, 0);
    nidx.op(SetUpval, 3, 0, 0, 0);
    nidx.op(Return0, 0, 0, 0, 0);
    let p = func(&mut vm, 8, |a, vm| {
        let (pi, pn) = (a.proto(idx.build()), a.proto(nidx.build()));
        let _ = pn;
        let (ki, kn) = (a.k(vm.string(b"__index")), a.k(vm.string(b"__newindex")));
        let (ksm, ssm) = global(a, vm, "setmetatable");
        let s: Vec<i32> = (0..2).map(|_| a.site()).collect();
        a.op(GetGlobal, 0, ksm, 0, ssm);
        a.op(NewTable, 1, 0, 0, 0);
        a.op(NewTable, 2, 0, 2, 0);
        a.op(Closure, 3, pi, 0, 0);
        a.op(SetField, 2, ki, 3, s[0]);
        a.op(NewTable, 4, 0, 0, 0);
        a.op(SetField, 2, kn, 4, s[1]);
        a.op(Call, 0, 3, 2, 0);
        a.op(GetIndexI, 5, 0, 7, 0);
        a.op(SetIndexI, 0, 3, 5, 0);
        a.op(GetIndexI, 6, 4, 3, 0);
        a.op(GetIndexI, 7, 0, 3, 0);
        a.op(Return, 5, 4, 0, 0);
    });
    assert_eq!(ints(&run(&mut vm, p, &[]).unwrap()), [107, 107, 103]);
}

/// A metatable with `name` = a function of two parameters returning `n`.
#[test]
fn operator_metamethods() {
    for (ev, op, want) in [("__add", Add, 7), ("__lt", Jlt, 1), ("__le", Jle, 1), ("__eq", Jeq, 1), ("__concat", Concat, 7), ("__len", Len, 7), ("__unm", Unm, 7)] {
        let mut vm = vm();
        let mut h = Asm::new("h", 3).params(2, false);
        h.op(LoadI, 2, 7, 0, 0);
        h.op(Return1, 2, 0, 0, 0);
        let p = func(&mut vm, 8, |a, vm| {
            let hp = a.proto(h.build());
            let ke = a.k(vm.string(ev.as_bytes()));
            let (ksm, ssm) = global(a, vm, "setmetatable");
            let s = a.site();
            a.op(NewTable, 1, 0, 1, 0);
            a.op(Closure, 2, hp, 0, 0);
            a.op(SetField, 1, ke, 2, s);
            a.op(GetGlobal, 2, ksm, 0, ssm);
            a.op(NewTable, 3, 0, 0, 0);
            a.op(Move, 4, 1, 0, 0);
            a.op(Call, 2, 3, 2, 0);
            a.op(NewTable, 3, 0, 0, 0);
            a.op(GetGlobal, 4, ksm, 0, ssm);
            a.op(Move, 6, 1, 0, 0);
            a.op(Move, 5, 3, 0, 0);
            a.op(Call, 4, 3, 2, 0);
            match op {
                Jlt | Jle | Jeq => {
                    a.op(op, 2, 3, 0, 2);
                    a.op(LoadI, 0, 0, 0, 0);
                    a.op(Return1, 0, 0, 0, 0);
                    a.op(LoadI, 0, 1, 0, 0);
                }
                Concat => {
                    a.op(Move, 5, 2, 0, 0);
                    a.op(Move, 6, 3, 0, 0);
                    a.op(Concat, 0, 5, 6, 0);
                }
                _ => {
                    a.op(op, 0, 2, 3, 0);
                }
            }
            a.op(Return1, 0, 0, 0, 0);
        });
        let r = run(&mut vm, p, &[]).unwrap();
        assert_eq!(r[0].as_int(), want, "{ev}");
    }
}

#[test]
fn generic_for_with_next_visits_every_entry() {
    let mut vm = vm();
    let p = func(&mut vm, 12, |a, vm| {
        let (kn, sn) = global(a, vm, "next");
        let kx = a.k(vm.string(b"x"));
        let kf = a.k(Value::float(0.5));
        let s = a.site();
        a.op(NewTable, 0, 0, 0, 0);
        for r in 1..=3 {
            a.op(LoadI, r, r, 0, 0);
        }
        a.op(SetList, 0, 3, 0, 0);
        a.op(LoadI, 1, 100, 0, 0);
        a.op(SetField, 0, kx, 1, s);
        a.op(LoadK, 2, kf, 0, 0);
        a.op(LoadI, 1, 1000, 0, 0);
        a.op(SetIndex, 0, 2, 1, 0);
        a.op(LoadI, 1, 0, 0, 0);
        a.op(GetGlobal, 2, kn, 0, sn);
        a.op(Move, 3, 0, 0, 0);
        a.op(LoadNil, 4, 1, 0, 0);
        let prep = a.op(TForPrep, 2, 0, 0, 0);
        let body = a.here();
        a.op(Add, 1, 1, 7, 0);
        let call = a.here();
        a.op(TForCall, 2, 0, 2, 0);
        let back = a.op(TForLoop, 2, 0, 0, 0);
        a.patch(prep, call);
        a.patch(back, body);
        a.op(Return1, 1, 0, 0, 0);
    });
    assert_eq!(ints(&run(&mut vm, p, &[]).unwrap()), [1106]);
}

#[test]
fn many_dynamic_keys_make_a_dictionary() {
    let mut vm = vm();
    let t = vm.table();
    for i in 0..200 {
        let k = vm.string(format!("k{i}").as_bytes());
        // SAFETY: `t` and `k` are live Values owned by `vm`.
        unsafe { vm.set_unchecked(t, k, Value::int(i)) }.unwrap();
    }
    for i in (0..200).step_by(2) {
        let k = vm.string(format!("k{i}").as_bytes());
        // SAFETY: `t` and `k` are live Values owned by `vm`.
        unsafe { vm.set_unchecked(t, k, Value::NIL) }.unwrap();
    }
    let k = vm.string(b"k77");
    // SAFETY: `t` and `k` are live Values owned by `vm`.
    assert_eq!(unsafe { vm.get_unchecked(t, k) }.as_int(), 77);
    let (mut n, mut key) = (0, Value::NIL);
    while let Some((k, _)) = unsafe { vm.next_unchecked(t, key) }.unwrap() {
        n += 1;
        key = k;
    }
    assert_eq!(n, 100);
}

#[test]
fn numeric_for_loops_cover_floats_and_edges() {
    let run_for = |start: Value, limit: Value, step: Value| -> Vec<String> {
        let mut vm = vm();
        let p = func(&mut vm, 8, |a, _| {
            let (k0, k1, k2) = (a.k(start), a.k(limit), a.k(step));
            a.op(NewTable, 0, 0, 0, 0);
            a.op(LoadK, 1, k0, 0, 0);
            a.op(LoadK, 2, k1, 0, 0);
            a.op(LoadK, 3, k2, 0, 0);
            let prep = a.op(ForPrep, 1, 0, 0, 0);
            let top = a.here();
            a.op(Len, 6, 0, 0, 0);
            a.op(AddI, 6, 6, 1, 0);
            a.op(SetIndex, 0, 6, 4, 0);
            let back = a.op(ForLoop, 1, 0, 0, 0);
            a.patch(back, top);
            a.patch(prep, a.here());
            a.op(Return1, 0, 0, 0, 0);
        });
        let t = run(&mut vm, p, &[]).unwrap()[0];
        // SAFETY: `t` and each integer key are live values from this VM.
        let n = unsafe { vm.raw_len_unchecked(t) }.unwrap();
        (1..=n).map(|i| { let v = unsafe { vm.get_unchecked(t, Value::int(i as i64)) }; text(&mut vm, v) }).collect()
    };
    let (i, f) = (Value::int, Value::float);
    assert_eq!(run_for(i(1), i(3), i(1)), ["1", "2", "3"]);
    assert_eq!(run_for(i(3), i(1), i(-1)), ["3", "2", "1"]);
    assert_eq!(run_for(i(1), i(0), i(1)), Vec::<String>::new());
    assert_eq!(run_for(i(1), f(2.5), i(1)), ["1", "2"]);
    assert_eq!(run_for(f(0.5), i(1), f(0.25)), ["0.5", "0.75", "1.0"]);
    assert_eq!(run_for(i(ql::value::INT_MAX - 1), f(ql::value::INT_MAX as f64 + 1.0), i(1)).len(), 3);
}

#[test]
fn collection_keeps_live_values() {
    let mut vm = vm();
    let p = func(&mut vm, 10, |a, vm| {
        let kx = a.k(vm.string(b"x"));
        let kn = a.k(Value::int(300_000));
        let s: Vec<i32> = (0..2).map(|_| a.site()).collect();
        a.op(NewTable, 0, 0, 0, 0);
        a.op(LoadI, 1, 1, 0, 0);
        a.op(LoadK, 2, kn, 0, 0);
        a.op(LoadI, 3, 1, 0, 0);
        let prep = a.op(ForPrep, 1, 0, 0, 0);
        let top = a.here();
        a.op(NewTable, 5, 0, 1, 0);
        a.op(SetField, 5, kx, 4, s[0]);
        a.op(Move, 6, 4, 0, 0);
        a.op(Move, 7, 4, 0, 0);
        a.op(Concat, 6, 6, 7, 0);
        a.op(JgtI, 4, 1000, 0, 1);
        a.op(SetIndex, 0, 4, 5, 0);
        let back = a.op(ForLoop, 1, 0, 0, 0);
        a.patch(back, top);
        a.patch(prep, a.here());
        a.op(GetIndexI, 7, 0, 777, 0);
        a.op(GetField, 7, 7, kx, s[1]);
        a.op(Len, 8, 0, 0, 0);
        a.op(Return, 7, 3, 0, 0);
    });
    let r = run(&mut vm, p, &[]).map_err(|e| text(&mut vm, e)).unwrap();
    assert_eq!(ints(&r), [777, 1000]);
}
