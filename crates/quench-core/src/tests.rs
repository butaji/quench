use crate::eval::run;
use crate::kernel::Machine;
use crate::read::{print, read};

fn eval_str(src: &str) -> String {
    let mut m = Machine::default();
    let v = run(&mut m, src).unwrap_or_else(|f| panic!("{src}: {f:?}"));
    print(&m.store, v)
}

#[test]
fn read_print_round_trip() {
    let mut m = Machine::default();
    let src = "(a (b 1 -2 3.5) 'c ())";
    let t = read(&mut m.store, src).unwrap();
    assert_eq!(print(&m.store, t), "(a (b 1 -2 3.5) (quote c) ())");
}

#[test]
fn byte_strings_round_trip_exactly() {
    let mut m = Machine::default();
    let bytes = b"a\"b\\c\n\t\x00\xff\xc3\xa9 \x7f";
    let t = m.store.bytes(bytes);
    let text = print(&m.store, t);
    let back = read(&mut m.store, &text).unwrap();
    assert_eq!(back, t, "printed as {text}");
}

#[test]
fn hash_consing_shares_equal_terms() {
    let mut m = Machine::default();
    let a = read(&mut m.store, "(f (g x) 1)").unwrap();
    let b = read(&mut m.store, "(f (g x) 1)").unwrap();
    assert_eq!(a, b);
}

#[test]
fn arithmetic_and_closures() {
    assert_eq!(eval_str("(+ 1 (* 2 3))"), "7");
    assert_eq!(eval_str("((fn (x y) (- x y)) 10 4)"), "6");
    assert_eq!(eval_str("(let ((x 2) (y (+ x 1))) (* x y))"), "6");
    assert_eq!(eval_str("(/ 1.0 4)"), "0.25");
}

#[test]
fn recursion_through_globals() {
    let src = "(define fib (fn (n) (if (< n 2) n (+ (fib (- n 1)) (fib (- n 2)))))) (fib 15)";
    assert_eq!(eval_str(src), "610");
}

#[test]
fn terms_are_data() {
    assert_eq!(eval_str("(item '(a b c) 1)"), "b");
    assert_eq!(eval_str("(eval (list '+ 2 3))"), "5");
    assert_eq!(eval_str("(concat '(1 2) (list 3))"), "(1 2 3)");
}

#[test]
fn delimited_continuations() {
    // The continuation of the shift is (+ 1 []); calling it twice gives 1 + (1 + 10).
    assert_eq!(eval_str("(reset (+ 1 (shift k (k (k 10)))))"), "12");
    // Escaping: the shift body's value replaces the whole reset.
    assert_eq!(eval_str("(+ 100 (reset (+ 1 (shift k 5))))"), "105");
}

#[test]
fn memory_cells() {
    assert_eq!(eval_str("(let ((a (alloc 2))) (store! a 1 42) (load a 1))"), "42");
}

#[test]
fn facts_rise_and_retire_dependents() {
    let src = "
      (lattice! 'type 'int 'num) (lattice! 'type 'f64 'num) (lattice! 'type 'num 'any)
      (assert! 'x 'type 'int)
      (depend! 'x 'type 'residual-1)
      (define before (retired? 'residual-1))
      (assert! 'x 'type 'int)
      (define same (retired? 'residual-1))
      (define now (assert! 'x 'type 'f64))
      (list before same now (retired? 'residual-1))";
    assert_eq!(eval_str(src), "(false false num true)");
}

#[test]
fn constants_sit_under_their_class() {
    let src = "(lattice! 'type 'int 'num) (lattice! 'type 'num 'any)
      (assert! 'k 'type 5) (assert! 'k 'type 7)";
    assert_eq!(eval_str(src), "int");
}

#[test]
fn guarded_rules_rewrite_to_normal_form() {
    let src = "
      (lattice! 'type 'int 'num) (lattice! 'type 'num 'any)
      (rule! '(rule add-zero (+ ?x 0) ?x))
      (rule! '(rule mul-one (* ?x 1) ?x))
      (rule! '(rule int-double (+ ?x ?x) (shl ?x 1) (guard (?x type int))))
      (assert! 'n 'type 'int)
      (list (rewrite '(* (+ y 0) 1) 100) (rewrite '(+ n n) 100) (rewrite '(+ y y) 100))";
    assert_eq!(eval_str(src), "(y (shl n 1) (+ y y))");
}

#[test]
fn rules_retire_like_any_dependent() {
    let src = "
      (rule! '(rule r (f ?x) (g ?x)))
      (define a (rewrite '(f 1) 10))
      (retire! '(rule r (f ?x) (g ?x)))
      (list a (rewrite '(f 1) 10))";
    assert_eq!(eval_str(src), "((g 1) (f 1))");
}

#[test]
fn byte_strings_and_output() {
    let mut m = Machine::default();
    let src = r#"(out! (bytes-concat "n=" (num->bytes (+ 40 2)))) (out! "\n") (bytes-len "héllo")"#;
    let v = run(&mut m, src).unwrap();
    assert_eq!(print(&m.store, v), "6");
    assert_eq!(m.out, b"n=42\n");
}

#[test]
fn primitives_describe_themselves() {
    assert_eq!(eval_str("(prim-info '+)"), "(+ 2 pure num ())");
    assert_eq!(eval_str("(len (prim-cost '+))"), "6");
    assert_eq!(eval_str("(prim-info 'store!)"), "(store! 3 write any ())");
    assert_eq!(eval_str("(item (prim-info 'table-get) 4)"), "table-get-ref");
    assert_eq!(eval_str("(len (prim-cost 'store!))"), "6");
}

#[test]
fn equal_terms_share_an_id_and_cells_know_their_length() {
    assert_eq!(eval_str("(eq (term-id (list 1 2)) (term-id '(1 2)))"), "true");
    assert_eq!(eval_str("(cell-len (alloc 5))"), "5");
}
