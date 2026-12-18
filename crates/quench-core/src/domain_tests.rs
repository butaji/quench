//! Differential tests: every kernel row with a word row runs on a corpus of argument tuples in
//! both worlds. The word result must read back (`Heap::to_term`) as the term result, and the
//! two must fault alike. Equal values must be equal words, in both worlds.

use crate::domain::{Domain, VARIADIC};
use crate::heap::Heap;
use crate::heap::tests::WIDE;
use crate::kernel::{self, Machine, PRIMS, Prim, lookup_name};
use crate::repr::word::Boxed;
use crate::term::{Store, T};

const PAST_I32: i64 = i32::MAX as i64 + 1;
const FORTY_BITS: i64 = 1 << 40;
const SEVEN: i64 = 7;
const EIGHT: i64 = SEVEN + 1;
const MIN_CASES: usize = 150;
/// Cells and digits are kept small in the corpus: `alloc` and `f64-fixed` size their output by
/// their argument, and a row must not be tested by exhausting memory.
const MAX_TEST_CELLS: i64 = 8;
const MAX_TEST_DIGITS: i64 = 40;
/// Longest tuple tried for a variadic row.
const MAX_VARIADIC: usize = 3;
/// The term-world hash is the term's index; the word-world hash is a mixed word. Only the
/// equality of hashes is shared, so this row is checked by `hashes_follow_equality`.
const HASH_ROW: &str = "term-id";

/// An argument, built the same way in each world.
#[derive(Clone, Debug)]
enum Sample {
    Int(i64),
    Double(f64),
    Bytes(&'static [u8]),
    Sym(&'static str),
    List(Vec<Sample>),
    /// A cell of the given contents.
    Cell(Vec<Sample>),
}

fn build<D: Domain>(d: &mut D, s: &Sample) -> D::Value {
    match s {
        Sample::Int(i) => d.int(*i),
        Sample::Double(x) => d.f64(*x),
        Sample::Bytes(b) => d.bytes(b),
        Sample::Sym(name) => d.sym(name),
        Sample::List(items) => {
            let vs: Vec<D::Value> = items.iter().map(|x| build(d, x)).collect();
            d.list(&vs)
        }
        Sample::Cell(items) => {
            let cell = d.cell_new(items.len());
            let addr = d.cell_addr(cell).expect("a cell");
            for (i, x) in items.iter().enumerate() {
                let v = build(d, x);
                d.cell_store(addr, i, v);
            }
            cell
        }
    }
}

fn pool() -> Vec<Sample> {
    use Sample::{Bytes, Cell, Double, Int, List, Sym};
    vec![
        Int(0),
        Int(1),
        Int(-1),
        Int(SEVEN),
        Int(-SEVEN),
        Int(FORTY_BITS),
        Int(WIDE),
        Int(-WIDE),
        Int(PAST_I32),
        Int(i64::MAX),
        Int(i64::MIN),
        Double(0.0),
        Double(-0.0),
        Double(1.5),
        Double(-2.25),
        Double(f64::NAN),
        Double(f64::INFINITY),
        Double(1e300),
        Bytes(b""),
        Bytes(b"abc"),
        Bytes(b"x\0y"),
        Bytes(b"10"),
        Bytes(b" 2.5 "),
        Bytes(b"true"),
        Sym("true"),
        Sym("false"),
        Sym("foo"),
        List(vec![]),
        List(vec![Int(1), Int(2)]),
        List(vec![Sym("a"), Bytes(b"b"), Double(3.5)]),
        List(vec![List(vec![Int(1)]), List(vec![])]),
        Cell(vec![]),
        Cell(vec![Int(5), Sym("x")]),
        Cell(vec![Int(1)]),
    ]
}

/// Every tuple of `n` samples from the pool.
fn tuples(pool: &[Sample], n: usize) -> Vec<Vec<Sample>> {
    (0..n).fold(vec![vec![]], |acc, _| {
        acc.iter()
            .flat_map(|t| {
                pool.iter().map(move |s| {
                    let mut next = t.clone();
                    next.push(s.clone());
                    next
                })
            })
            .collect()
    })
}

/// Whether the corpus may run `p` on `args`: sizes that would exhaust memory are not tried.
fn admissible(p: &Prim, args: &[Sample]) -> bool {
    match (p.name, args) {
        ("alloc", [Sample::Int(n), ..]) => (0..=MAX_TEST_CELLS).contains(n),
        (name, [_, Sample::Int(digits)]) if name.starts_with("f64-") => (0..=MAX_TEST_DIGITS).contains(digits),
        _ => true,
    }
}

/// Doubles agree when they are the same bits or both NaN (a word world canonicalizes NaN).
fn same_term(store: &Store, a: T, b: T) -> bool {
    a == b || matches!((store.as_f64(a), store.as_f64(b)), (Some(x), Some(y)) if x.is_nan() && y.is_nan())
}

fn has_cell(s: &Sample) -> bool {
    match s {
        Sample::Cell(_) => true,
        Sample::List(items) => items.iter().any(has_cell),
        _ => false,
    }
}

/// Runs `p` on `args` in both worlds and checks that they agree.
fn check(p: &Prim, args: &[Sample]) {
    let mut term = Machine::default();
    let mut heap = Heap::new();
    let ta: Vec<T> = args.iter().map(|s| build(&mut term, s)).collect();
    let wa: Vec<Boxed> = args.iter().map(|s| build(&mut heap, s)).collect();
    let on_terms = kernel::call(&mut term, p, &ta);
    let on_words = kernel::call_word(&mut heap, p, &wa).expect("a shared row");
    let case = format!("{} {args:?}", p.name);
    let addressed = args.iter().any(has_cell);
    if p.name == HASH_ROW {
        assert!(on_words.is_ok_and(|w| heap.as_int(w).is_some()), "{case}");
        return;
    }
    match (on_terms, on_words) {
        (Ok(t), Ok(w)) => {
            let back = heap.to_term(w, &mut term.store);
            if !addressed {
                assert!(same_term(&term.store, t, back), "{case}: terms {t:?} words {back:?}");
            }
        }
        (Err(t), Err(w)) => {
            let back = w.map(|v| heap.to_term(v, &mut term.store));
            assert!(addressed || t == back, "{case}");
        }
        // A cell's integer address is its term index in one world and its arena offset in the
        // other: a row that takes an address as a number may succeed in one world and fault in the
        // other, so the outcomes of such cases are not compared.
        _ if addressed => {}
        (t, w) => panic!("{case}: terms {t:?} words {:?}", w.is_ok()),
    }
    assert_eq!(term.out, heap.out, "{case}");
}

#[test]
fn shared_rows_agree_in_both_worlds() {
    let pool = pool();
    let mut cases = 0;
    for p in PRIMS.iter().filter(|p| p.word.is_some()) {
        let arities = match p.arity {
            Some(n) => n..=n,
            None => 0..=MAX_VARIADIC,
        };
        for n in arities {
            for args in tuples(&pool, n).iter().filter(|args| admissible(p, args)) {
                check(p, args);
                cases += 1;
            }
        }
    }
    assert!(cases >= MIN_CASES, "only {cases} cases");
}

#[test]
fn hashes_follow_equality_in_both_worlds() {
    let mut term = Machine::default();
    let mut heap = Heap::new();
    let values: Vec<Sample> = pool().into_iter().filter(|s| !matches!(s, Sample::Cell(_))).collect();
    let terms: Vec<T> = values.iter().map(|s| build(&mut term, s)).collect();
    let words: Vec<Boxed> = values.iter().map(|s| build(&mut heap, s)).collect();
    for (i, (&ti, &wi)) in terms.iter().zip(&words).enumerate() {
        for (&tj, &wj) in terms.iter().zip(&words) {
            assert_eq!(ti == tj, heap.to_term(wi, &mut term.store) == heap.to_term(wj, &mut term.store), "{i}");
            assert_eq!(ti == tj, heap.eq(wi, wj), "{i}");
            if heap.eq(wi, wj) {
                assert_eq!(heap.hash(wi), heap.hash(wj));
            }
        }
    }
}

const NO_PARAMS: i64 = 0;
const TWO_PARAMS: i64 = 2;
const FIVE: i64 = 5;

/// `fn-arity` reads the fixed parameter count of a closure, and `VARIADIC` for one whose parameter
/// is a single symbol, in both worlds; a value that is not a function faults in both.
#[test]
fn fn_arity_reads_the_parameter_count_in_both_worlds() {
    let row = PRIMS.iter().find(|p| p.name == "fn-arity").expect("the fn-arity row");
    let mut term = Machine::default();
    let mut heap = Heap::new();
    // `None` is a variadic closure: its parameter list is the one symbol `args`.
    let cases: [(Option<&[&str]>, i64); 3] = [(Some(&[]), NO_PARAMS), (Some(&["a", "b"]), TWO_PARAMS), (None, VARIADIC)];
    for (params, want) in cases {
        let (nil, body) = (term.store.nil, term.store.atom("body"));
        let names = match params {
            Some(names) => {
                let syms: Vec<T> = names.iter().map(|n| term.store.atom(n)).collect();
                term.store.list(&syms)
            }
            None => term.store.atom("args"),
        };
        let closure = term.store.app("closure", &[names, body, nil]);
        let on_terms = kernel::call(&mut term, row, &[closure]).expect("a closure has an arity");
        assert_eq!(term.store.as_int(on_terms), Some(want), "terms {params:?}");
        let word = heap.new_closure(0, want, Box::new([]));
        let on_words = kernel::call_word(&mut heap, row, &[word]).expect("a shared row").expect("a closure has an arity");
        assert_eq!(heap.as_int(on_words), Some(want), "words {params:?}");
    }
    let (five_t, five_w) = (term.int(FIVE), heap.int(FIVE));
    assert!(kernel::call(&mut term, row, &[five_t]).is_err(), "terms: an integer is not a function");
    assert!(kernel::call_word(&mut heap, row, &[five_w]).is_some_and(|r| r.is_err()), "words: an integer is not a function");
}

/// The row `name`, which every test below runs in both worlds.
fn row(name: &str) -> &'static Prim {
    lookup_name(name).expect("a kernel row")
}

#[test]
fn prim_info_agrees_in_both_worlds() {
    let info = row("prim-info");
    let cost = row("prim-cost");
    for p in PRIMS {
        check(info, &[Sample::Sym(p.name)]);
        check(cost, &[Sample::Sym(p.name)]);
    }
    for not_a_row in [Sample::Sym("no-such-row"), Sample::Int(1)] {
        check(info, &[not_a_row]);
    }
}

#[test]
fn try_prim_agrees_in_both_worlds() {
    use Sample::{Int, List, Sym};
    let try_prim = row("try-prim");
    let cases = [
        vec![Sym("+"), List(vec![Int(SEVEN), Int(1)])],
        vec![Sym("+"), List(vec![Sym("a"), Int(1)])],
        vec![Sym("+"), Int(1)],
        vec![Sym("no-such-row"), List(vec![])],
        vec![Int(1), List(vec![])],
    ];
    for args in &cases {
        check(try_prim, args);
    }
}

#[test]
fn try_prim_folds_a_row_to_its_value() {
    use Sample::{Int, List, Sym};
    let mut term = Machine::default();
    let args = [build(&mut term, &Sym("+")), build(&mut term, &List(vec![Int(SEVEN), Int(1)]))];
    let folded = kernel::call(&mut term, row("try-prim"), &args).expect("folds");
    assert_eq!(folded, build(&mut term, &List(vec![Int(EIGHT)])));
}

#[test]
fn term_only_rows_have_no_value_on_words() {
    use Sample::{Int, List, Sym};
    let args = [Sym("retired?"), List(vec![Int(1)])];
    let mut term = Machine::default();
    let mut heap = Heap::new();
    let ta: Vec<T> = args.iter().map(|s| build(&mut term, s)).collect();
    let wa: Vec<Boxed> = args.iter().map(|s| build(&mut heap, s)).collect();
    let on_terms = kernel::call(&mut term, row("try-prim"), &ta).expect("a term result");
    let on_words = kernel::call_word(&mut heap, row("try-prim"), &wa).expect("a shared row").expect("a result");
    assert_ne!(on_terms, term.store.nil, "retired? runs on terms");
    assert_eq!(on_words, heap.nil(), "retired? has no word row: nothing folds");
}

#[test]
fn globals_resolve_in_both_worlds_and_survive_collection() {
    use Sample::Sym;
    let mut term = Machine::default();
    let mut heap = Heap::new();
    let (name, t_name) = (term.store.atom("f"), term.store.atom("t"));
    let (tf, wf) = (term.store.int(SEVEN), heap.int(SEVEN));
    let (tt, wt) = (term.store.list(&[tf]), heap.list(&[wf]));
    term.globals.insert(term.store.as_sym(name).expect("a sym"), tf);
    term.globals.insert(term.store.as_sym(t_name).expect("a sym"), tt);
    heap.define_global("f", wf);
    heap.define_global("t", wt);
    let global = row("global");
    let names = [("f", build(&mut term, &Sym("f")), build(&mut heap, &Sym("f"))), ("t", build(&mut term, &Sym("t")), build(&mut heap, &Sym("t")))];
    for (n, tn, wn) in names {
        let expect = match n {
            "f" => term.store.list(&[tf]),
            _ => term.store.list(&[tt]),
        };
        let on_terms = kernel::call(&mut term, global, &[tn]).expect("a global");
        assert_eq!(on_terms, expect, "{n}");
        let none: &[Boxed] = &[];
        heap.collect([none]);
        let on_words = kernel::call_word(&mut heap, global, &[wn]).expect("a shared row").expect("a global");
        let back = heap.to_term(on_words, &mut term.store);
        assert_eq!(back, expect, "{n} on words");
    }
    let unbound = build(&mut term, &Sym("nothing"));
    let wunbound = build(&mut heap, &Sym("nothing"));
    assert_eq!(kernel::call(&mut term, global, &[unbound]).expect("nil"), term.store.nil);
    assert_eq!(kernel::call_word(&mut heap, global, &[wunbound]).expect("shared").expect("nil"), heap.nil());
}
