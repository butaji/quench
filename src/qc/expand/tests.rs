//! The expander's checks.

use super::expand_all;
use crate::block::{Blocks, Ref};
use crate::qc::reader::read_all;

/// `src` read and expanded into `b`.
fn expanded_in(b: &mut Blocks, src: &str) -> Vec<Ref> {
    let forms = read_all(b, src.as_bytes()).unwrap();
    let forms = b.items(forms.payload()).to_vec();
    expand_all(b, &forms, &[])
}

/// `src` expanded, as text.
fn lowered(src: &str) -> String {
    let mut b = Blocks::default();
    let forms = expanded_in(&mut b, src);
    let mut out = String::new();
    for f in forms {
        b.write(f, 0, &mut out);
        out.push(' ');
    }
    out
}

/// A unique value is updated in place, a shared one copied; a function consuming its argument
/// gets an in-place entry its unique callers use.
#[test]
fn unique_values_update_in_place() {
    let fill = lowered("(define (fill t i n) (if (> i n) t (fill (conj t i) (+ i 1) n))) (fill (list) 1 5)");
    assert!(fill.contains("(fill%u (list) 1 5)") && fill.contains("put!") && !fill.contains("(conj"), "{fill}");
    let shared = lowered("(let ((a (list 1 2)) (b (assoc a 1 9))) (get a 1))");
    assert!(shared.contains("(assoc a 1 9)") && !shared.contains("put!"), "{shared}");
    let fresh = lowered("(let ((a (assoc (table) 1 3))) (assoc a 1 4))");
    assert!(!fresh.contains("(assoc"), "{fresh}");
}

/// A function whose result comes out of a `cond` clause or a `let-values` body is unique, so the
/// table its caller threads on stays in place.
#[test]
fn cond_and_let_values_results_are_unique() {
    let src = "(define (push t v) (cond ((= v 0) t) (else (conj t v)))) \
               (define (two) (return 1 2)) \
               (define (step t) (let-values ((a b) (two)) (push t a))) \
               (define (run t n) (if (= n 0) t (run (step t) (- n 1)))) (run (list) 3)";
    let run = lowered(src);
    assert!(run.contains("(run%u (step%u t)") && !run.contains("(conj"), "{run}");
}

/// `letrec*` names shadow an outer unique value in their inits and body: no in-place update.
#[test]
fn letrec_names_shadow_unique_values() {
    let out = lowered("(define (f t) (letrec* ((t (list 1))) (assoc t 1 2)))");
    assert!(out.contains("(assoc t 1 2)"), "{out}");
}

/// The generated compilers' functions, `(set! f (fn ...))` in a top-level `do`, and `letrec*`
/// functions update in place as a `define`'s do; a name a parameter also binds is no function.
#[test]
fn set_and_letrec_functions_update_in_place() {
    let set = lowered("(do (set! fill (fn (t i) (if (> i 3) t (fill (conj t i) (+ i 1))))) (fill (list) 1))");
    assert!(set.contains("(fill%u (list) 1)") && set.contains("(set! fill%u (fn") && !set.contains("(conj"), "{set}");
    let rec = lowered("(define (g) (letrec* ((go (fn (t i) (if (> i 3) t (go (assoc t i i) (+ i 1)))))) (go (table) 1)))");
    assert!(rec.contains("(go%u (table) 1)") && !rec.contains("(assoc"), "{rec}");
    let shadowed = lowered("(define (h go t) (go (conj t 1))) (do (set! go (fn (t) (conj t 2))) (go (list)))");
    assert!(!shadowed.contains("go%u"), "{shadowed}");
}

/// `+` and `*` fold left to binary ops; no operand is their identity, one operand is itself.
#[test]
fn variadic_arithmetic_folds_left() {
    assert_eq!(lowered("(+ a b c d)"), "(+ (+ (+ a b) c) d) ");
    assert_eq!(lowered("(* a b)"), "(* a b) ");
    assert_eq!(lowered("(+)"), "0 ");
    assert_eq!(lowered("(*)"), "1 ");
    assert_eq!(lowered("(* x)"), "x ");
    assert_eq!(lowered("'(+ 1 2 3)"), "(quote (+ 1 2 3)) ");
}

/// Pure structural `match` lowers to core `let`/`if`/`=`/`get`/`kind` and leaves ordinary calls
/// like `(match pat arg env)` alone.
#[test]
fn pure_match_desugars_and_preserves_calls() {
    let m = "(match x ((Add a b) (+ a b)) (0 0) (_ -1))";
    let out = lowered(m);
    assert!(out.contains("(let ((__m0 x))") && out.contains("(= (kind __m0) \"table\")") && out.contains("(= (get __m0 1) \"Add\")") && out.contains("(let ((a (get __m0 2)) (b (get __m0 3))) (+ a b))"), "{out}");
    let path = "qc/t.qc";
    assert!(crate::qc::mutations::check(path, m).is_ok());
    assert!(crate::qc::mutations::check(path, &out).is_ok());
    assert_eq!(lowered("(match pat arg env)"), "(match pat arg env) ");
}

/// Destructuring `let`, named `let`, `record`, threading pipes, `when`/`unless` compose fractally
/// and lower to in-place `put!` via `unique::lower`.
#[test]
fn fractal_pure_sugar_lowers_and_optimizes() {
    let destr = lowered("(let (((a _ c) pair) (x 1)) (+ a (+ c x)))");
    assert!(destr.contains("(let ((__d0 pair) (a (get __d0 1)) (c (get __d0 3)) (x 1))"), "{destr}");

    let nlet = lowered("(let loop ((t (list)) (i 1)) (if (> i 5) t (loop (conj t i) (+ i 1))))");
    assert!(nlet.contains("letrec*") && nlet.contains("put!") && !nlet.contains("(conj"), "{nlet}");

    let rec = lowered("(record \"a\" 1 \"b\" 2)");
    assert!(rec.contains("put!") && !rec.contains("(assoc"), "{rec}");

    assert_eq!(lowered("(-> x f (g 1 2))"), "(g (f x) 1 2) ");
    assert_eq!(lowered("(->> x f (g 1 2))"), "(g 1 2 (f x)) ");
    assert_eq!(lowered("(when c a b)"), "(if c (do a b)) ");
    assert_eq!(lowered("(unless c a)"), "(if (not c) a) ");

    let combo = "(-> (record \"k\" 1) (match ((Tag a) a) (_ (let ((x 2)) (when x x)))))";
    let path = "qc/s.qc";
    assert!(crate::qc::mutations::check(path, combo).is_ok());
    let out = lowered(combo);
    assert!(crate::qc::mutations::check(path, &out).is_ok());
}

/// `each`, `let*`, multi-body `match`, `else`, `(or ...)`, and nested structural patterns lower
/// cleanly into core QuenchCode (`for`, `let`, `if`, `or`, `and`, `get`).
#[test]
fn fractal_each_let_star_and_nested_match() {
    let e2 = lowered("(each (x xs) (f x))");
    assert!(e2.contains("(for (__i") && e2.contains("(len __e") && e2.contains("(get __e"), "{e2}");
    let e3 = lowered("(each (i x xs) (f i x))");
    assert!(e3.contains("(for (i 1 (len __e") && e3.contains("(x (get __e"), "{e3}");
    let ls = lowered("(let* (((a b) p) (c (+ a b))) c)");
    assert!(ls.contains("(let ((__d") && ls.contains("(c (+ a b))"), "{ls}");
    let nm = lowered("(match s ((For (VarDecl _ ds) _ _ body) (f ds) (g body)) ((or \"a\" \"b\") 1) (else 0))");
    assert!(nm.contains("(= (get __m0 1) \"For\")") && nm.contains("(= (get __m1 1) \"VarDecl\")") && nm.contains("(do (f ds) (g body))") && nm.contains("(or (= __m0 \"a\") (= __m0 \"b\"))"), "{nm}");
    assert_eq!(lowered("'(each (x xs) x)"), "(quote (each (x xs) x)) ");
}
