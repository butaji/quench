//! Hand-assembled micro loops for per-instruction cost (callgrind): `micro loop N` runs
//! `for i=1,N do s=(s+i)%65536 end`, `micro field N` runs `for i=1,N do o.x=(o.x+1)%65536 end`.

use ql::asm::Asm;
use ql::op::Op::*;
use ql::value::Value;
use ql::{Vm, op::Op};

const MODULUS: i64 = 65536;

fn counted(vm: &mut Vm, a: &mut Asm, n: i64, body: impl FnOnce(&mut Vm, &mut Asm)) {
    let kn = a.k(vm.int(n));
    a.op(LoadI, 1, 1, 0, 0);
    a.op(LoadK, 2, kn, 0, 0);
    a.op(LoadI, 3, 1, 0, 0);
    let prep = a.op(ForPrep, 1, 0, 0, 0);
    let top = a.here();
    body(vm, a);
    let back = a.op(ForLoop, 1, 0, 0, 0);
    a.patch(back, top);
    a.patch(prep, a.here());
}

fn sum_loop(vm: &mut Vm, n: i64) -> Box<ql::proto::Proto> {
    let mut a = Asm::new("loop", 6);
    let km = a.k(Value::int(MODULUS));
    a.op(LoadI, 0, 0, 0, 0);
    counted(vm, &mut a, n, |_, a| {
        a.op(Add, 0, 0, 4, 0);
        a.op(ModK, 0, 0, km, 0);
    });
    a.op(Return1, 0, 0, 0, 0);
    a.build()
}

fn field_loop(vm: &mut Vm, n: i64) -> Box<ql::proto::Proto> {
    let mut a = Asm::new("field", 6);
    let (km, kx) = (a.k(Value::int(MODULUS)), a.k(vm.string(b"x")));
    let s: Vec<i32> = (0..4).map(|_| a.site()).collect();
    a.op(NewTable, 0, 0, 1, 0);
    a.op(LoadI, 1, 0, 0, 0);
    a.op(SetField, 0, kx, 1, s[0]);
    counted(vm, &mut a, n, |_, a| {
        a.op(GetField, 5, 0, kx, s[1]);
        a.op(AddI, 5, 5, 1, 0);
        a.op(ModK, 5, 5, km, 0);
        a.op(SetField, 0, kx, 5, s[2]);
    });
    a.op(GetField, 1, 0, kx, s[3]);
    a.op(Return1, 1, 0, 0, 0);
    a.build()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let n: i64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(100);
    let mut vm = Vm::new();
    let p = match args.get(1).map(String::as_str) {
        Some("field") => field_loop(&mut vm, n),
        _ => sum_loop(&mut vm, n),
    };
    // SAFETY: `p` and all arguments were built for this VM.
    let f = unsafe { vm.load_unchecked(p) };
    // SAFETY: `f` belongs to this VM and has no heap arguments.
    let r = unsafe { vm.call_unchecked(f, &[]) }.expect("runs");
    println!("{:?}", r[0]);
    let _ = Op::Move;
}
