//! The design's axioms as folds over every Block the repository has: L7, check once (no fact
//! guarded twice in a region, no stable fact guarded), over mix's residuals and the op Blocks the
//! handlers are printed from; L8, functional core (no core definition reaches an edge operation),
//! over qc/*.qc.

use super::*;
use crate::qc::mix::{call, data, list, shown, text, vm_with_mix};
use crate::dev::laws::laws;

laws! {


fn axiom_vm() -> Vm {
    let (mut vm, _) = vm_with_mix().unwrap();
    load(&mut vm).unwrap();
    vm
}

/// `(guards...)` of program data: (dup, stable).
fn guard_counts(vm: &mut Vm, prog: Value) -> (i64, i64) {
    let alg = vm.get_global("GUARDS");
    let co = vm.get_global("SRC");
    let seq = vm.string(b"do");
    let items = vm.items(prog);
    let block = list(vm, &std::iter::once(seq).chain(items).collect::<Vec<_>>());
    let hylo = vm.get_global("hylo");
    let r = vm.call(hylo, &[alg, co, block, Value::NIL]).unwrap_or_else(|e| panic!("{}", shown(vm, e)))[0];
    let field = |vm: &mut Vm, k: &str| {
        let k = vm.string(k.as_bytes());
        vm.index_value(r, k).unwrap().as_int()
    };
    (field(vm, "dup"), field(vm, "stable"))
}

fn src_guards(vm: &mut Vm, src: &str) -> (i64, i64) {
    let prog = data(vm, src).unwrap();
    guard_counts(vm, prog)
}

/// The guard algebra sees what it must: a re-test in a guard's region, a guard of a stable fact.
#[law]
fn l7_guards_count_retests() {
    let mut vm = axiom_vm();
    assert_eq!(src_guards(&mut vm, "(if (= (kind x) \"int\") (if (= (kind x) \"int\") 1 2) 3)"), (1, 0));
    assert_eq!(src_guards(&mut vm, "(if (= (kind x) \"int\") 1 (if (= (kind x) \"int\") 2 3))"), (1, 0));
    assert_eq!(src_guards(&mut vm, "(do (if (= (kind x) \"int\") 1 2) (if (= (kind x) \"int\") 3 4))"), (0, 0));
    assert_eq!(src_guards(&mut vm, "(if (= (kind (stable \"PI\")) \"int\") 1 2)"), (0, 1));
}

/// L7 over mix's residuals (the first projection of qc-interp on its programs, and T8's) and over
/// every op Block.
#[law]
fn l7_check_once_everywhere() {
    let mut vm = axiom_vm();
    let interp = concat!(include_str!("../../../qc/interp-core.qc"), include_str!("../../../qc/qc-interp.qc"));
    load_source(&mut vm, interp, "qc-interp").unwrap();
    let programs = [
        "(define (fib n) (if (< n 2) n (+ (fib (- n 1)) (fib (- n 2))))) (fib 20)",
        "(define (pick x) (cond ((< x 0) 'neg) ((= x 0) 'zero) (else 'pos))) (.. (pick -1) (pick 0) (pick 3))",
        "(define (sum n) (let ((i 0) (s 0)) (while (< i n) (set! s (+ s i)) (set! i (+ i 1))) s)) (sum 100)",
    ];
    let mut residuals = Vec::new();
    for p in programs {
        let prog = data(&mut vm, p).unwrap();
        residuals.push(specialize(&mut vm, interp, "qi-run", &[false], &[prog]));
    }
    let t8 = "(define (as-int x) (if (= (kind x) \"int\") x 0))
              (define (f x) (if (= (kind x) \"int\") (+ (as-int x) (as-int x)) (if (= (kind x) \"int\") 1 2)))";
    residuals.push(specialize(&mut vm, t8, "f", &[true], &[]));
    for r in residuals {
        let t = text(&mut vm, r);
        assert_eq!(guard_counts(&mut vm, r), (0, 0), "{t}");
    }
    let names = vm.get_global("OP-NAMES");
    for n in vm.items(names) {
        let name = shown(&mut vm, n);
        let r = load_source(&mut vm, &format!("(get (hylo GUARDS OPS (get OP-BLOCKS \"{name}\") nil) \"dup\")"), "op").unwrap();
        assert_eq!(r.as_int(), 0, "{name} re-tests a fact");
    }
}

fn specialize(vm: &mut Vm, src: &str, entry: &str, division: &[bool], svals: &[Value]) -> Value {
    let prog = data(vm, src).unwrap();
    let entry = vm.string(entry.as_bytes());
    let d: Vec<Value> = division.iter().map(|&d| if d { Value::TRUE } else { Value::FALSE }).collect();
    let division = list(vm, &d);
    let svals = list(vm, svals);
    let prefix = vm.string(b"r");
    let r = call(vm, "mix", &[prog, entry, division, svals, prefix]).unwrap();
    vm.registry.push(r);
    r
}

}
