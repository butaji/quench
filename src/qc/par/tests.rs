//! The laws of `par-map` over generated inputs (par-laws.qc, gen.qc's generator): it is `map`,
//! and its output does not depend on the number of workers.

use crate::block::{Blocks, Ref};
use crate::laws;
use crate::qc::algebra::{ALGEBRAS, FOLD, GEN, source};
use crate::qc::mix::load_source;
use crate::qc::{mixrt, primitives};
use crate::value::Value;
use crate::vm::Vm;

laws! {

const LAW_SRC: &str = "src/qc/par/laws.qc";
/// Inputs per law, and the seed that names them.
const CASES: i64 = 24;
const SEED: i64 = 20_261_219;
const MAPPED: [&str; 4] = ["law-square", "law-fib", "law-shape", "law-fails"];
const WORKERS: [usize; 3] = [1, 2, 4];

/// A QuenchCode session's VM with the generator (gen.qc, over the algebras' registers),
/// `map-list` (unfold-prims.qc) and the laws.
fn par_vm() -> Vm {
    let mut vm = Vm::new();
    primitives::register(&mut vm);
    mixrt::register(&mut vm);
    #[cfg(feature = "clif")]
    let unfold = crate::vm::clif::UNFOLD;
    #[cfg(not(feature = "clif"))]
    let unfold = "qc/unfold-prims.qc";
    for path in [FOLD, ALGEBRAS[0], GEN, unfold, LAW_SRC] {
        load_source(&mut vm, &source(path).unwrap(), path).unwrap_or_else(|e| panic!("{path}: {e}"));
    }
    vm
}

/// A map's value or error, as a datum.
type Outcome = Result<Ref, Ref>;

/// A map's outcome as a datum of `b`.
fn outcome(vm: &mut Vm, b: &mut Blocks, r: Result<Value, Value>) -> Outcome {
    match r {
        Ok(v) => Ok(super::data::encode(vm, b, v).expect("a law's results are data")),
        Err(e) => Err(super::data::error(vm, b, e)),
    }
}

/// Each generated input with each mapped function: `map-list`'s outcome, then `par-map`'s on
/// each worker count, as data of `b`.
fn outcomes(b: &mut Blocks) -> Vec<(Outcome, Vec<Outcome>)> {
    let mut vm = par_vm();
    let (input, map_list) = (vm.get_global("law-input"), vm.get_global("map-list"));
    let mut out = Vec::new();
    for k in 0..CASES {
        let xs = vm.call(input, &[Value::int(k), Value::int(SEED)]).unwrap()[0];
        vm.registry.push(xs);
        for f in MAPPED.map(|f| vm.get_global(f)) {
            let map = vm.call(map_list, &[f, xs]).map(|r| r[0]);
            let map = outcome(&mut vm, b, map);
            let par = WORKERS.map(|n| super::map_on(&mut vm, f, xs, n)).map(|r| outcome(&mut vm, b, r));
            out.push((map, par.to_vec()));
        }
    }
    out
}

fn same(b: &Blocks, x: Outcome, y: Outcome) -> bool {
    match (x, y) {
        (Ok(x), Ok(y)) | (Err(x), Err(y)) => b.same(x, y),
        _ => false,
    }
}

#[law]
fn par_map_is_map() {
    let mut b = Blocks::default();
    for (map, par) in outcomes(&mut b) {
        assert!(same(&b, map, par[WORKERS.len() - 1]), "par-map differs from map");
    }
}

#[law]
fn par_map_output_is_independent_of_the_workers() {
    let mut b = Blocks::default();
    for (_, par) in outcomes(&mut b) {
        assert!(par.iter().all(|&p| same(&b, p, par[0])), "par-map's output depends on its workers");
    }
}

}
