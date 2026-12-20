//! The primitives of bench/prims/*.lua, hand-assembled as luac 5.4 compiles them, for per-op Ir
//! (callgrind) ahead of the compiler: `prims NAME N`.

use ql::Vm;
use ql::asm::Asm;
use ql::op::Op::*;
use ql::proto::Proto;
use ql::value::Value;

/// `for i = 1, N do body end` with the loop's registers at `f` (control variable `f + 3`); N is R0.
fn for_n(a: &mut Asm, f: i32, body: impl FnOnce(&mut Asm)) {
    a.op(LoadI, f, 1, 0, 0);
    a.op(Move, f + 1, 0, 0, 0);
    a.op(LoadI, f + 2, 1, 0, 0);
    let prep = a.op(ForPrep, f, 0, 0, 0);
    let top = a.here();
    body(a);
    let back = a.op(ForLoop, f, 0, 0, 0);
    a.patch(back, top);
    a.patch(prep, a.here());
}

/// `{k1 = R[v1], ...}` into register `t`.
fn record(a: &mut Asm, vm: &mut Vm, t: i32, fields: &[(&str, i32)]) {
    a.op(NewTable, t, 0, fields.len() as i32, 0);
    for &(name, v) in fields {
        let (k, s) = (a.k(vm.string(name.as_bytes())), a.site());
        a.op(SetField, t, k, v, s);
    }
}

fn field(a: &mut Asm, vm: &mut Vm, name: &str) -> (i32, i32) {
    (a.k(vm.string(name.as_bytes())), a.site())
}

fn build(vm: &mut Vm, name: &str) -> Box<Proto> {
    let mut a = Asm::new(name, 12).params(1, false);
    match name {
        "loop" => {
            a.op(LoadI, 1, 0, 0, 0);
            for_n(&mut a, 2, |_| {});
        }
        "arith" => {
            a.op(LoadI, 1, 1, 0, 0);
            a.op(LoadI, 2, 2, 0, 0);
            for_n(&mut a, 4, |a| {
                a.op(LoadI, 8, 6, 0, 0);
                a.op(Sub, 8, 8, 1, 0);
                a.op(Sub, 3, 8, 2, 0);
            });
        }
        "field_get" => {
            a.op(LoadI, 2, 1, 0, 0);
            a.op(LoadNil, 3, 0, 0, 0);
            record(&mut a, vm, 1, &[("size", 2), ("next", 3)]);
            let (k, s) = field(&mut a, vm, "size");
            for_n(&mut a, 3, |a| {
                a.op(GetField, 2, 1, k, s);
            });
        }
        "field_inc" => {
            a.op(LoadI, 2, 0, 0, 0);
            record(&mut a, vm, 1, &[("n", 2)]);
            let ((kg, sg), (_, ss)) = (field(&mut a, vm, "n"), field(&mut a, vm, "n"));
            for_n(&mut a, 2, |a| {
                a.op(GetField, 6, 1, kg, sg);
                a.op(AddI, 6, 6, 1, 0);
                a.op(SetField, 1, kg, 6, ss);
            });
        }
        "field_set" => {
            a.op(LoadI, 2, 1, 0, 0);
            a.op(LoadBool, 3, 0, 0, 0);
            record(&mut a, vm, 1, &[("size", 2), ("next", 3)]);
            let (k, s) = field(&mut a, vm, "next");
            for_n(&mut a, 2, |a| {
                a.op(SetField, 1, k, 5, s);
            });
        }
        "global_call" => {
            a.op(LoadBool, 1, 1, 0, 0);
            let (k, s) = field(&mut a, vm, "assert");
            let km = a.k(vm.string(b"msg"));
            for_n(&mut a, 2, |a| {
                a.op(GetGlobal, 6, k, 0, s);
                a.op(Move, 7, 1, 0, 0);
                a.op(LoadK, 8, km, 0, 0);
                a.op(Call, 6, 3, 1, 0);
            });
        }
        "index_get" | "index_set" | "nested_get" => {
            a.op(NewTable, 1, 3, 0, 0);
            for r in 1..=3 {
                a.op(LoadI, 1 + r, r, 0, 0);
            }
            a.op(SetList, 1, 3, 0, 0);
            if name == "nested_get" {
                let (k, s) = field(&mut a, vm, "piles");
                a.op(Move, 2, 1, 0, 0);
                a.op(NewTable, 1, 0, 1, 0);
                a.op(SetField, 1, k, 2, s);
            }
            a.op(LoadI, 3, 2, 0, 0);
            let (k, s) = field(&mut a, vm, "piles");
            match name {
                "index_get" => for_n(&mut a, 4, |a| {
                    a.op(GetIndex, 2, 1, 3, 0);
                }),
                "index_set" => for_n(&mut a, 4, |a| {
                    a.op(SetIndex, 1, 3, 7, 0);
                }),
                _ => for_n(&mut a, 4, |a| {
                    a.op(GetField, 8, 1, k, s);
                    a.op(GetIndex, 2, 8, 3, 0);
                }),
            }
        }
        "method_call" => {
            let mut m = Asm::new("m", 3).params(3, false);
            m.op(Return0, 0, 0, 0, 0);
            let mp = a.proto(m.build());
            a.op(NewTable, 1, 0, 0, 0);
            a.op(Closure, 2, mp, 0, 0);
            let (k, s) = field(&mut a, vm, "m");
            a.op(SetField, 1, k, 2, s);
            let s2 = a.site();
            for_n(&mut a, 2, |a| {
                a.op(SelfMethod, 6, 1, k, s2);
                a.op(Move, 8, 5, 0, 0);
                a.op(LoadI, 9, 2, 0, 0);
                a.op(Call, 6, 4, 1, 0);
            });
        }
        "recursion" => {
            let mut f = Asm::new("f", 7).params(3, false).upval(true, 1);
            f.op(JeqI, 0, 0, 1, 2);
            f.op(LoadI, 3, 0, 0, 0);
            f.op(Return1, 3, 0, 0, 0);
            f.op(GetUpval, 3, 0, 0, 0);
            f.op(AddI, 4, 0, -1, 0);
            f.op(Move, 5, 2, 0, 0);
            f.op(Move, 6, 1, 0, 0);
            f.op(TailCall, 3, 4, 0, 0);
            let fp = a.proto(f.build());
            a.op(Closure, 1, fp, 0, 0);
            a.op(LoadI, 2, 0, 0, 0);
            for_n(&mut a, 3, |a| {
                a.op(Move, 7, 1, 0, 0);
                a.op(LoadI, 8, 10, 0, 0);
                a.op(LoadI, 9, 1, 0, 0);
                a.op(LoadI, 10, 2, 0, 0);
                a.op(Call, 7, 4, 2, 0);
                a.op(Add, 2, 2, 7, 0);
            });
        }
        "table_ctor" => {
            let ((ks, ss), (kn, sn)) = (field(&mut a, vm, "size"), field(&mut a, vm, "next"));
            for_n(&mut a, 2, |a| {
                a.op(NewTable, 1, 0, 2, 0);
                a.op(SetField, 1, ks, 5, ss);
                a.op(LoadNil, 6, 0, 0, 0);
                a.op(SetField, 1, kn, 6, sn);
            });
        }
        "test_compare" => {
            a.op(LoadI, 4, 1, 0, 0);
            record(&mut a, vm, 1, &[("size", 4)]);
            a.op(LoadI, 4, 2, 0, 0);
            record(&mut a, vm, 2, &[("size", 4)]);
            a.op(LoadI, 3, 0, 0, 0);
            let ((k, s1), (_, s2)) = (field(&mut a, vm, "size"), field(&mut a, vm, "size"));
            for_n(&mut a, 4, |a| {
                a.op(Test, 2, 0, 1, 4);
                a.op(GetField, 8, 1, k, s1);
                a.op(GetField, 9, 2, k, s2);
                a.op(Jle, 9, 8, 1, 1);
                a.op(AddI, 3, 3, 1, 0);
            });
        }
        _ => panic!("unknown primitive {name}"),
    }
    a.op(Return0, 0, 0, 0, 0);
    a.build()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let n: i64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1000);
    let mut vm = Vm::new();
    let p = build(&mut vm, args.get(1).map_or("loop", String::as_str));
    // SAFETY: the example builds its prototype and arguments from this VM.
    let f = unsafe { vm.load_unchecked(p) };
    // SAFETY: `f` and the integer argument are live values owned by this VM.
    if let Err(e) = unsafe { vm.call_unchecked(f, &[Value::int(n)]) } {
        // SAFETY: `e` is the error Value returned by this VM.
        eprintln!("error: {}", String::from_utf8_lossy(&unsafe { vm.print_value_unchecked(e) }));
        std::process::exit(1);
    }
    // The heap's teardown is not part of any operation's cost.
    std::mem::forget(vm);
}
