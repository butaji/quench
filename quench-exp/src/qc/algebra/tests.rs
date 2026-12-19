//! The laws of the Block algebra as property tests over generated Blocks (gen.qc, a fixed seed),
//! the hylomorphism's fusion, and fold specialized by mix.

use super::*;
use crate::vm::ops::PRIMS;
use crate::qc::mix::{call, shown, vm_with_mix};
use crate::dev::laws::laws;

laws! {

/// The generators of law inputs and the laws, read from disk when a law runs.
const GEN: &str = "src/qc/algebra/gen.qc";
const LAW_SRC: &str = "src/qc/algebra/laws.qc";
/// Cases per law, and the seed that names them.
const CASES: i64 = 2000;
const SEED: i64 = 20_261_218;

fn law_vm() -> (Vm, Value) {
    let (mut vm, qc) = vm_with_mix().unwrap();
    load(&mut vm).unwrap();
    load_source(&mut vm, &source(GEN).unwrap(), "gen").unwrap();
    load_source(&mut vm, &source(LAW_SRC).unwrap(), "laws").unwrap();
    call(&mut vm, "rng-seed!", &[Value::int(SEED)]).unwrap();
    (vm, qc)
}

/// QuenchCode source evaluated: its last form's value, shown.
fn eval(vm: &mut Vm, src: &str) -> String {
    let v = load_source(vm, src, "eval").unwrap_or_else(|e| panic!("{e}\n{src}"));
    shown(vm, v)
}

fn law(vm: &mut Vm, name: &str) -> Value {
    call(vm, name, &[Value::int(CASES)]).unwrap_or_else(|e| panic!("{name}: {e}"))
}

#[law]
fn l1_cost_is_a_monoid_homomorphism() {
    let (mut vm, _) = law_vm();
    let r = law(&mut vm, "law-l1");
    assert!(r.is_nil(), "{}", shown(&mut vm, r));
}

#[law]
fn l2_the_printer_is_a_functor() {
    let (mut vm, _) = law_vm();
    let r = law(&mut vm, "law-l2");
    assert!(r.is_nil(), "{}", shown(&mut vm, r));
}

#[law]
fn l3_facts_are_sound() {
    let (mut vm, _) = law_vm();
    let r = law(&mut vm, "law-l3");
    assert!(r.is_nil(), "{}", shown(&mut vm, r));
}

#[law]
fn l4_facts_only_move_down() {
    let (mut vm, _) = law_vm();
    let r = law(&mut vm, "law-l4");
    assert!(r.is_nil(), "{}", shown(&mut vm, r));
}

/// L5, Jones optimality, is `mix::tests::first_projection_of_qc_interp_is_the_program` (T1).
#[law]
fn l6_disjoint_blocks_commute() {
    let (mut vm, _) = law_vm();
    let r = law(&mut vm, "law-l6");
    assert!(r.is_int(), "{}", shown(&mut vm, r));
    eprintln!("L6: {} disjoint pairs of {CASES}", r.as_int());
    assert!(r.as_int() > CASES / 4, "too few disjoint pairs: {}", r.as_int());
}

/// The hylomorphism folds the Block its coalgebra describes without building it: no table is
/// allocated, where cata after ana builds every node.
#[law]
fn hylo_builds_no_intermediate_block() {
    let (mut vm, _) = law_vm();
    let fused = vm.get_global("hylo");
    let (size, fib) = (vm.get_global("SIZE"), vm.get_global("FIB-SIZE"));
    let seed = Value::int(16);
    let before = vm.heap.tables.iter().count();
    let r = vm.call(fused, &[size, fib, seed, Value::NIL]).unwrap()[0];
    assert_eq!(vm.heap.tables.iter().count(), before, "hylo allocated");
    let built = eval(&mut vm, "(cata SIZE (ana FIB 16) nil)");
    assert_eq!(shown(&mut vm, r), built);
    assert!(vm.heap.tables.iter().count() > before, "ana builds the Block");
    assert_eq!(eval(&mut vm, "(sexp (ana FIB 2))"), "(seq (prim move (r 1) (i 1)) (prim move (r 1) (i 0)))");
}

#[law]
fn cost_reads_the_vm_prim_table() {
    let (mut vm, _) = law_vm();
    let cost = |name: &str| PRIMS.iter().find(|p| p.0 == name).unwrap().1;
    let r = eval(&mut vm, "(cata COST '(seq (prim arith (r 1) Arith::Add (r 2) (r 3)) (prim goto (prim pick (prim differs (t 0) (n c)) (j d) next))) nil)");
    assert_eq!(r, (cost("arith") + cost("goto") + cost("pick") + cost("differs")).to_string());
}
/// P1 on the fold: mix specializes fold to a static algebra, the Block dynamic. The Trick on
/// the constructor names makes each algebra operation a direct call, so the residual is the
/// traversal for that domain with no algebra lookup left, and it computes what fold does.
#[law]
fn fold_specializes_to_its_algebra() {
    let (mut vm, qc) = law_vm();
    let src: String = std::iter::once(FOLD).chain(ALGEBRAS).map(|p| source(p).unwrap()).collect();
    let prog = crate::qc::mix::data(&mut vm, &src).unwrap();
    for (alg, ops) in [("COST", ["cost-prim", "cost-add"]), ("PP", ["pp-leaf", "pp-cat"]), ("FOOTPRINT", ["fp-leaf", "fp-union"])] {
        let entry = vm.string(b"cata");
        let division = crate::qc::mix::list(&mut vm, &[Value::FALSE, Value::TRUE, Value::TRUE]);
        let a = vm.get_global(alg);
        let svals = crate::qc::mix::list(&mut vm, &[a]);
        let prefix = vm.string(alg.as_bytes());
        let residual = call(&mut vm, "mix", &[prog, entry, division, svals, prefix]).unwrap();
        vm.registry.push(residual);
        let text = crate::qc::mix::text(&mut vm, residual);
        for op in ops {
            assert!(text.contains(&format!("({op} ")), "{op} is a direct call\n{text}");
        }
        for lookup in ["(get %", "global-get", "\"seq-cat\"", "\"test\"", "(and "] {
            assert!(!text.contains(lookup), "{lookup} left in the residual\n{text}");
        }
        let proto = crate::qc::mix::compile_data(&mut vm, qc, residual, alg).unwrap_or_else(|e| panic!("{e}\n{text}"));
        let f = crate::qc::boot::run(&mut vm, proto).unwrap()[0];
        vm.registry.push(f);
        eval(&mut vm, "(define PROBE (gen-block 3 WHOLE-CALLS 0))");
        let b = vm.get_global("PROBE");
        let got = vm.call(f, &[b, Value::NIL]).unwrap()[0];
        let want = eval(&mut vm, &format!("(cata {alg} PROBE nil)"));
        assert_eq!(shown(&mut vm, got), want);
    }
}

/// The op Blocks of qc/ops/*.qc folded: every op has a fast-path cost, built from its prims', and
/// the build-time budget rejects a Block over it.
#[law]
fn cost_of_every_op() {
    let (mut vm, _) = law_vm();
    let cost = |name: &str| PRIMS.iter().find(|p| p.0 == name).unwrap().1;
    let names = vm.get_global("OP-NAMES");
    let mut table = Vec::new();
    for n in vm.items(names) {
        let name = shown(&mut vm, n);
        let c = eval(&mut vm, &format!("(cost-of \"{name}\")"));
        assert!(c.parse::<u32>().is_ok(), "{name}: {c}");
        table.push(format!("{name}={c}"));
    }
    eprintln!("op costs: {}", table.join(" "));

    assert!(table.len() > 60, "{} ops", table.len());
    assert_eq!(eval(&mut vm, "(cost-of \"AddI\")"), (cost("arith") + cost("goto")).to_string());
    assert_eq!(eval(&mut vm, "(cost-of \"Jmp\")"), cost("goto").to_string());
    let jeq = cost("eq") + cost("goto") + cost("pick") + cost("differs");
    assert_eq!(eval(&mut vm, "(cost-of \"Jeq\")"), jeq.to_string());
    assert_eq!(eval(&mut vm, "(sexp (budget 20 (get OP-BLOCKS \"AddI\")))"), eval(&mut vm, "(sexp (get OP-BLOCKS \"AddI\"))"));
    assert!(load_source(&mut vm, "(budget 5 (get OP-BLOCKS \"AddI\"))", "over").unwrap_err().contains("budget"));
}

/// The builder's entry: the cost of any Block and of every op as Rust calls, well under the
/// feedback loop's 100 ms, and the prims and defblocks a Block's results depend on.
#[law]
fn the_builder_queries_are_fast() {
    let t = std::time::Instant::now();
    let mut a = Algebras::load().unwrap();
    let loaded = t.elapsed();
    let (costs, took) = a.op_costs().unwrap();
    eprintln!("algebras loaded in {loaded:?}; {} op costs in {took:?}", costs.len());
    assert!(took < std::time::Duration::from_millis(100), "{took:?}");
    let jeq = "(seq (or (prim eq (t 0) (r a) (r b)) (prim raw-eq (t 0) (r a) (r b))) (call branch (t 0)))";
    let t = std::time::Instant::now();
    let c = a.block_cost(jeq).unwrap();
    eprintln!("one Block's cost in {:?}", t.elapsed());
    assert_eq!(c, a.op_cost("JeqK").unwrap(), "its one goto is the op's dispatch");
    assert_eq!(a.block_deps(jeq).unwrap(), ["branch", "differs", "eq", "goto", "pick", "raw-eq"]);
}

}
