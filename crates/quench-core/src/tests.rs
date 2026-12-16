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
    assert_eq!(eval_str("(prim-info '+)"), "(+ 2 pure num)");
    assert_eq!(eval_str("(prim-info 'store!)"), "(store! 3 write any)");
}

mod sites {
    use crate::eval::run;
    use crate::kernel::Machine;
    use crate::read::{print, read};
    use crate::sig::{declare, fits};
    use crate::site::Sites;

    fn machine(src: &str) -> Machine {
        let mut m = Machine::default();
        declare(&mut m);
        run(&mut m, src).unwrap_or_else(|f| panic!("{src}: {f:?}"));
        m
    }

    const PRELUDE: &str = "
      (lattice! 'type 'int 'num) (lattice! 'type 'f64 'num) (lattice! 'type 'num 'any)
      (rule! '(rule int-double (+ ?x ?x) (shl ?x 1) (guard (?x type int))))
      (assert! 'n 'type 'int)";

    #[test]
    fn a_site_rewrites_once_on_first_demand() {
        let mut m = machine(PRELUDE);
        let mut sites = Sites::default();
        let term = read(&mut m.store, "(+ n n)").unwrap();
        let site = sites.site(&mut m, term, None);
        assert_eq!(sites.resolve(site), term);
        let (residual, reads) = sites.demand_with(&mut m, site);
        assert_eq!(print(&m.store, residual), "(shl n 1)");
        assert_eq!(reads.map(|r| r.len()), Some(1));
        assert_eq!(sites.demand_with(&mut m, site), (residual, None));
    }

    #[test]
    fn a_rising_fact_retires_the_smallest_site() {
        let mut m = machine(PRELUDE);
        let mut sites = Sites::default();
        // The parent's own rewrite read no fact: only a change in the child's signature
        // reaches it.
        let (outer, inner) = (read(&mut m.store, "(g x)").unwrap(), read(&mut m.store, "(+ n n)").unwrap());
        let parent = sites.site(&mut m, outer, None);
        let child = sites.site(&mut m, inner, Some(parent));
        sites.demand(&mut m, parent);
        sites.demand(&mut m, child);
        run(&mut m, "(assert! 'n 'type 'f64)").unwrap();
        assert_eq!(sites.apply_retirements(&mut m), [child]);
        assert_eq!(sites.resolve(child), inner);
        let again = sites.demand(&mut m, child);
        assert_eq!(print(&m.store, again), "(+ n n)");
    }

    #[test]
    fn a_changed_signature_retires_the_parent_too() {
        let mut m = machine(PRELUDE);
        let mut sites = Sites::default();
        let (outer, inner) = (read(&mut m.store, "(g x)").unwrap(), read(&mut m.store, "(+ n n)").unwrap());
        let parent = sites.site(&mut m, outer, None);
        let child = sites.site(&mut m, inner, Some(parent));
        sites.demand(&mut m, parent);
        sites.demand(&mut m, child);
        run(&mut m, "(assert! '(shl n 1) 'type 'int)").unwrap();
        run(&mut m, "(assert! 'n 'type 'f64)").unwrap();
        assert_eq!(sites.apply_retirements(&mut m), [child, parent]);
    }

    #[test]
    fn the_polyvariance_cap_is_a_fact() {
        let mut m = machine("(assert! 'core 'variants 1)");
        let mut sites = Sites::default();
        let term = read(&mut m.store, "(f x)").unwrap();
        let first = sites.site(&mut m, term, None);
        assert_eq!(sites.site(&mut m, term, None), first);
    }

    #[test]
    fn arguments_fit_parameters_by_signature() {
        let mut m = machine(&format!(
            "{PRELUDE} (assert! 'p 'type 'num) (assert! 'p 'effect 'read) (assert! 'n 'effect 'pure)"
        ));
        let (n, p) = (read(&mut m.store, "n").unwrap(), read(&mut m.store, "p").unwrap());
        assert!(fits(&mut m, n, p));
        assert!(!fits(&mut m, p, n));
    }
}
