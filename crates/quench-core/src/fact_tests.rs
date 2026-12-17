//! The fact rows on both worlds: the same lattice and the same sequence of `join`, `leq`, `fact`
//! and `assert!` give the same answers on terms and on words, and facts exported from words read
//! back on terms.

use crate::domain::{Domain, Outcome};
use crate::fact_rows;
use crate::heap::Heap;
use crate::kernel::Machine;
use crate::read;
use crate::residual::transfer;

/// The `type` lattice as `dsl/pe.qc` declares it.
const TYPE_LATTICE: &[(&str, &str)] = &[
    ("int", "num"),
    ("f64", "num"),
    ("num", "any"),
    ("bool", "any"),
    ("bytes", "any"),
    ("sym", "any"),
    ("list", "any"),
];

fn declare_types(m: &mut Machine) {
    let kind = m.store.atom("type");
    let kind = m.store.as_sym(kind).expect("a symbol");
    for &(child, parent) in TYPE_LATTICE {
        let (c, p) = (m.store.atom(child), m.store.atom(parent));
        m.facts.declare(kind, c, p);
    }
}

fn row<V: std::fmt::Debug>(r: Outcome<V>) -> V {
    r.unwrap_or_else(|f| panic!("row faulted: {f:?}"))
}

/// The sequence, run in one world. Its answers are returned in order.
// Each push runs a row on `d` in order: the rows have effects, so the order is the test.
#[allow(clippy::vec_init_then_push)]
fn sequence<D: Domain>(d: &mut D) -> Vec<D::Value> {
    let ty = d.sym("type");
    let (int, num, sym, any, bool_t, half) = (d.sym("int"), d.sym("num"), d.sym("sym"), d.sym("any"), d.sym("bool"), d.f64(0.5));
    let (x, foo) = (d.sym("x"), d.sym("foo"));
    let (five, one, two) = (d.int(5), d.int(1), d.int(2));
    let pair = d.list(&[one, two]);
    let pair_again = d.list(&[one, two]);
    let mut out = Vec::new();
    out.push(row(fact_rows::join(d, &[ty, int, half])));
    out.push(row(fact_rows::join(d, &[ty, int, sym])));
    out.push(row(fact_rows::leq(d, &[ty, int, num])));
    out.push(row(fact_rows::leq(d, &[ty, num, int])));
    out.push(row(fact_rows::fact(d, &[x, ty])));
    out.push(row(fact_rows::assert_fact(d, &[x, ty, int])));
    out.push(row(fact_rows::assert_fact(d, &[x, ty, half])));
    out.push(row(fact_rows::fact(d, &[x, ty])));
    out.push(row(fact_rows::assert_fact(d, &[x, ty, int])));
    out.push(row(fact_rows::assert_fact(d, &[x, ty, bool_t])));
    out.push(row(fact_rows::fact(d, &[x, ty])));
    out.push(row(fact_rows::assert_fact(d, &[five, ty, sym])));
    out.push(row(fact_rows::fact(d, &[five, ty])));
    out.push(row(fact_rows::assert_fact(d, &[pair, ty, int])));
    out.push(row(fact_rows::fact(d, &[pair_again, ty])));
    out.push(row(fact_rows::fact(d, &[foo, ty])));
    out.push(row(fact_rows::join(d, &[ty, five, half])));
    out.push(row(fact_rows::join(d, &[ty, pair, one])));
    out.push(row(fact_rows::join(d, &[ty, foo, x])));
    out.push(row(fact_rows::leq(d, &[ty, five, num])));
    out.push(row(fact_rows::join(d, &[ty, bool_t, sym])));
    out.push(row(fact_rows::leq(d, &[ty, bool_t, any])));
    out
}

#[test]
fn same_sequence_gives_same_answers_in_both_worlds() {
    let mut term = Machine::default();
    declare_types(&mut term);
    let mut heap = Heap::new();
    transfer(&mut term, &mut heap);
    let on_terms = sequence(&mut term);
    let on_words = sequence(&mut heap);
    assert_eq!(on_terms.len(), on_words.len());
    for (i, (&t, &w)) in on_terms.iter().zip(&on_words).enumerate() {
        assert_eq!(heap.to_term(w, &mut term.store), t, "answer {i}");
    }
}

/// The subjects of the test, built in one world, in the order `sequence` gives them the same facts.
fn subjects<D: Domain>(d: &mut D) -> Vec<D::Value> {
    let (one, two) = (d.int(1), d.int(2));
    let pair = d.list(&[one, two]);
    vec![d.sym("x"), d.sym("foo"), pair]
}

/// The type the lattice holds about `subject`.
fn type_of<D: Domain>(d: &mut D, subject: D::Value) -> D::Value {
    let ty = d.sym("type");
    row(fact_rows::fact(d, &[subject, ty]))
}

/// The type of every test subject in `d`, printed by `text`.
fn type_texts<D: Domain>(d: &mut D, mut text: impl FnMut(&mut D, D::Value) -> String) -> Vec<String> {
    let subjects = subjects(d);
    subjects
        .into_iter()
        .map(|s| {
            let t = type_of(d, s);
            text(d, t)
        })
        .collect()
}

#[test]
fn exported_facts_read_back_on_terms() {
    let mut term = Machine::default();
    declare_types(&mut term);
    let mut heap = Heap::new();
    transfer(&mut term, &mut heap);
    sequence(&mut heap);
    let on_heap = type_texts(&mut heap, |h, t| {
        let t = h.to_term(t, &mut term.store);
        read::print(&term.store, t)
    });

    let mut back = Machine::default();
    declare_types(&mut back);
    heap.export_facts(&mut back);
    let exported = type_texts(&mut back, |m, t| read::print(&m.store, t));
    assert_eq!(on_heap, exported);
    assert!(on_heap.iter().any(|s| s == "any") && on_heap.iter().any(|s| s == "int"), "{on_heap:?}");

    let mut again = Heap::new();
    transfer(&mut back, &mut again);
    let reread = type_texts(&mut again, |h, t| {
        let t = h.to_term(t, &mut term.store);
        read::print(&term.store, t)
    });
    assert_eq!(on_heap, reread);
}
