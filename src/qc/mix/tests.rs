//! mix on small subject programs: residual code shape and agreement with the unspecialized run.

use super::project::{self, QC_INTERP as QC};
use super::*;
use crate::laws;

laws! {

/// Specializes `src`'s `entry` with `division` (#t dynamic) to `svals`: the residual program text
/// and the residual entry function.
pub(super) fn specialize(vm: &mut Vm, qc: Value, src: &str, entry: &str, division: &[bool], svals: &[Value]) -> (String, Value) {
    let residual = project::specialize(vm, src, entry, division, svals, "t").unwrap_or_else(|e| panic!("specializing {entry}: {e}"));
    vm.root_forever(residual);
    let shown_text = text(vm, residual);
    let proto = compile_projected(vm, qc, residual, "residual").unwrap_or_else(|e| panic!("{e}\n{shown_text}"));
    let f = boot::run(vm, proto).unwrap_or_else(|e| panic!("{e}\n{shown_text}"))[0];
    vm.root_forever(f);
    (shown_text, f)
}

/// A residual program's entry: its last line, a residual function named by its contents.
fn entry_of(text: &str) -> &str {
    text.lines().last().unwrap_or_default()
}

pub(super) fn run(vm: &mut Vm, f: Value, args: &[Value]) -> String {
    let r = vm.call(f, args).unwrap_or_else(|e| panic!("{}", shown(vm, e)));
    shown(vm, r.first().copied().unwrap_or(Value::NIL))
}

#[law]
fn js_boolean_conversion_preserves_false_and_unknown_values() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    let src = "(define (run x) (if (es-to-bool #f) 1 (if (es-to-bool #t) 2 3)))";
    let (code, f) = specialize(&mut vm, qc, src, "run", &[true], &[]);
    assert!(!code.contains("es-to-bool"), "{code}");
    assert_eq!(run(&mut vm, f, &[Value::int(0)]), "2");
    let (code, _) = specialize(&mut vm, qc, "(define (run x) (es-to-bool x))", "run", &[true], &[]);
    assert!(code.contains("(es-to-bool %1)"), "{code}");
}

#[law]
fn js_string_conversion_respects_known_kinds() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    for (arg, expected) in [(r#""ok""#, "ok"), ("#f", "false"), ("#t", "true")] {
        let src = format!("(define (run x) (es-to-str {arg}))");
        let (code, f) = specialize(&mut vm, qc, &src, "run", &[true], &[]);
        assert!(!code.contains("es-to-str"), "{code}");
        assert_eq!(run(&mut vm, f, &[Value::int(0)]), expected);
    }
    let src = "(define (run x) (list (es-to-str (int+ x 1)) (es-to-str x)))";
    let (code, _) = specialize(&mut vm, qc, src, "run", &[true], &[]);
    assert!(code.contains("(es-num-to-str ") && code.contains("(es-to-str %1)"), "{code}");
}

const POWER: &str = "(define (power x n) (if (= n 0) 1 (* x (power x (- n 1)))))";

/// Two recursive groups share a leaf and have an edge in only one direction.
#[law]
fn call_components_preserve_cycle_boundaries() {
    let (mut vm, _) = vm_with_mix().unwrap();
    // Repeated calls share one edge. Neither quoted core data nor a
    // shadowed local call makes the top-level definition reachable.
    let src = "(define (entry x)
                 (let ((unused (fn (y) y)))
                   (list (a x) (c x) (leaf x) (a x) (unused x) '(call unused))))
               (define (a x) (b x))
               (define (b x) (if x (a x) (c x)))
               (define (c x) (d x))
               (define (d x) (if x (c x) (leaf x)))
               (define (leaf x) (leaf x))
               (define (unused x) (a x))";
    for root in ["entry", "c"] {
        let forms = data(&mut vm, src).unwrap();
        call(&mut vm, "collect", &[forms]).unwrap();
        let entry = vm.string(root.as_bytes());
        call(&mut vm, "reachable", &[entry]).unwrap();
        let labels = vm.get_global("COMPONENTS");
        let [entry, a, b, c, d, leaf, unused] = ["entry", "a", "b", "c", "d", "leaf", "unused"].map(|name| {
            let key = vm.string(name.as_bytes());
            vm.get(labels, key)
        });
        assert_eq!(unused, Value::NIL);
        assert_eq!(a, b);
        assert_eq!(c, d);
        assert_ne!(c, Value::NIL);
        assert_ne!(leaf, Value::NIL);
        assert_ne!(c, leaf);
        if root == "entry" {
            assert_ne!(entry, Value::NIL);
            assert_ne!(a, Value::NIL);
            assert_ne!(entry, a);
            assert_ne!(a, c);
        } else {
            assert_eq!(entry, Value::NIL);
            assert_eq!(a, Value::NIL);
        }
    }
}

#[law]
fn power_unfolds_to_straight_line_code() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    let (text, f) = specialize(&mut vm, qc, POWER, "power", &[true, false], &[Value::int(3)]);
    let t = entry_of(&text);
    assert_eq!(text, format!("(define ({t} %1) (* %1 (* %1 (* %1 1))))\n{t}\n"));
    assert_eq!(run(&mut vm, f, &[Value::int(5)]), "125");
}

/// A let-bound projection is the same decreasing argument as a direct get.
/// The recursive call is under dynamic control, so losing that fact would
/// make the specializer leave a call to the walker in the residual.
#[law]
fn structural_walk_follows_projection_aliases() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    let xs = boot::datum(&mut vm, b"(7 (8 (9 #f)))");
    vm.root_forever(xs);
    let mut forms = Vec::new();
    for step in ["(walk (get xs 2) skip)", "(let ((tail (get xs 2)) (rest tail)) (walk rest skip))"] {
        let source = format!(r#"
            (define STRUCTURAL '("walk"))
            (define (walk xs skip)
              (if xs (if skip {step} (get xs 1)) 0))"#);
        let (text, f) = specialize(&mut vm, qc, &source, "walk", &[false, true], &[xs]);
        assert_eq!(run(&mut vm, f, &[Value::FALSE]), "7");
        assert_eq!(run(&mut vm, f, &[Value::TRUE]), "0");
        forms.push(text);
    }
    assert_eq!(forms[0], forms[1]);
}

/// A fresh list containing a runtime value already has dynamic binding
/// time. Its recursive edge must not generalize a known list at entry.
#[law]
fn generalization_preserves_static_inputs_beside_dynamic_recursion() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    for (seed, want) in [(42, "42"), (17, "17")] {
        let src = format!(r#"
            (define (step xs n)
              (if (= n 0) (get xs 1) (step (list n) (- n 1))))
            (define (run n) (step (list {seed}) n))"#);
        let (text, f) = specialize(&mut vm, qc, &src, "run", &[true], &[]);
        assert_eq!(run(&mut vm, f, &[Value::int(0)]), want, "{text}");
        assert_eq!(run(&mut vm, f, &[Value::int(4)]), "1", "{text}");
        assert!(!text.contains(&format!("(list {seed})")), "{text}");
        assert!(!text.contains(&format!("(quote ({seed}))")), "{text}");
    }
}

#[law]
fn generalization_keeps_distinct_divisions_in_either_order() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    for calls in [
        "(step (list 42) 2 n) (step (list n) 2 n)",
        "(step (list n) 2 n) (step (list 42) 2 n)",
    ] {
        let src = format!(r#"
            (define (step xs acc n)
              (if (= n 0) (+ (get xs 1) acc)
                (step (list n) (+ acc 1) (- n 1))))
            (define (run n) (+ {calls}))"#);
        let (text, f) = specialize(&mut vm, qc, &src, "run", &[true], &[]);
        assert_eq!(run(&mut vm, f, &[Value::int(0)]), "46", "{text}");
        assert_eq!(run(&mut vm, f, &[Value::int(4)]), "14", "{text}");
        assert!(!text.contains("(list 42)") && !text.contains("(quote (42))"), "{text}");
    }
}

/// A growing static accumulator must still be generalized at the entry
/// call as well as the recursive edge, with no peeled first iteration.
#[law]
fn generalization_shares_the_loop_for_growing_static_inputs() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    let src = r#"
        (define (step x n) (if (= n 0) x (step (+ x 1) (- n 1))))
        (define (run n) (step 42 n))"#;
    let (text, f) = specialize(&mut vm, qc, src, "run", &[true], &[]);
    assert_eq!(run(&mut vm, f, &[Value::int(0)]), "42", "{text}");
    assert_eq!(run(&mut vm, f, &[Value::int(100)]), "142", "{text}");
    assert_eq!(text.matches("(if ").count(), 1, "{text}");
}

/// A runtime input needs a loop. Passing a known list to the same
/// structural walker must still expose its fields to specialization.
#[law]
fn structural_walk_keeps_static_calls_beside_dynamic_loops() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    let xs = boot::datum(&mut vm, b"(1 2 3)");
    vm.root_forever(xs);
    for calls in ["(sum xs n) (sum (list 3 5) n)", "(sum (list 3 5) n) (sum xs n)"] {
        let src = format!(r#"
            (define STRUCTURAL '(("sum" 1)))
            (define (sum items n)
              (let ((i 1) (total n))
                (while (<= i (len items))
                  (set! total (+ total (get items i)))
                  (set! i (+ i 1)))
                total))
            (define (run xs n) (+ {calls}))"#);
        let (text, f) = specialize(&mut vm, qc, &src, "run", &[true, true], &[]);
        assert_eq!(run(&mut vm, f, &[xs, Value::int(4)]), "22", "{text}");
        assert_eq!(text.matches("(while ").count(), 1, "{text}");
        assert!(!text.contains("(list ") && !text.contains("(quote (3 5)"), "{text}");
    }
}

#[law]
fn reassigned_projection_is_not_a_structural_alias() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    let source = r#"
        (define (read x) (get x 1))
        (define (choose xs flag)
          (let ((tail (get xs 2)))
            (if flag (set! tail (list 4)))
            (read tail)))"#;
    let xs = boot::datum(&mut vm, b"(7 (8))");
    vm.root_forever(xs);
    let (_, f) = specialize(&mut vm, qc, source, "choose", &[false, true], &[xs]);
    assert_eq!(run(&mut vm, f, &[Value::FALSE]), "8");
    assert_eq!(run(&mut vm, f, &[Value::TRUE]), "4");
    let functions = vm.get_global("FNS");
    let choose = vm.string(b"choose");
    let walked = vm.string(b"walked");
    let info = vm.get(functions, choose);
    let positions = vm.get(info, walked);
    assert_eq!(vm.get(positions, Value::int(1)), Value::NIL);
}

/// The throw is in an unfolded helper, outside the closure's syntax tree.
#[law]
fn forwarded_escape_crossing_a_closure_uses_runtime_target() {
    let src = "(define (exit-to k v) (throw k v))
               (define (run x)
                 (with-return (fn (k)
                   (let ((f (fn (v) (exit-to k v)))) (f x) 0))))";
    let (mut vm, qc) = vm_with_mix().unwrap();
    let (_, f) = specialize(&mut vm, qc, src, "run", &[true], &[]);
    assert_eq!(run(&mut vm, f, &[Value::int(17)]), "17");
}

#[law]
fn assigned_parameters_and_locals_keep_distinct_bindings() {
    let src = "(define (change y)
                 (let ((z y))
                   (set! y (+ y 1))
                   (set! z (+ z 2))
                   (+ (* y 10) z)))
               (define (run x) (+ (* (change x) 10) x))";
    let (mut vm, qc) = vm_with_mix().unwrap();
    let (_, f) = specialize(&mut vm, qc, src, "run", &[true], &[]);
    assert_eq!(run(&mut vm, f, &[Value::int(3)]), "453");
}

#[law]
fn written_persistent_copy_is_allocated_in_the_residual() {
    // Lifting a folded list preserves only its array part. Retain the named field too.
    let src = r#"(define (run x) (put! (assoc (list 1) "field" 2) 1 x) x)"#;
    let (mut vm, qc) = vm_with_mix().unwrap();
    let (text, f) = specialize(&mut vm, qc, src, "run", &[true], &[]);
    assert!(text.contains("field"), "{text}");
    assert_eq!(run(&mut vm, f, &[Value::int(3)]), "3");
}

#[law]
fn cell_transfer_preserves_argument_value_across_slot_numbers() {
    let src = "(define (expose c x) (list c x)) (define (run x) (let ((c (cell x))) (let ((pair (expose c x))) (cell-set! c 9) (cell-get (get pair 1)))))";
    let (mut vm, qc) = vm_with_mix().unwrap();
    let (_, f) = specialize(&mut vm, qc, src, "run", &[true], &[]);
    assert_eq!(run(&mut vm, f, &[Value::int(3)]), "9");
}

#[law]
fn cell_transfer_through_short_circuit_preserves_identity() {
    for fallback in ["nil", "x"] {
        let src = format!(r#"
            (define (run x)
              (let ((c (cell x)))
                (let ((pair (list (or c {fallback}) x)))
                  (cell-set! c 9)
                  (cell-get (get pair 1)))))"#);
        let (mut vm, qc) = vm_with_mix().unwrap();
        let (_, f) = specialize(&mut vm, qc, &src, "run", &[true], &[]);
        assert_eq!(run(&mut vm, f, &[Value::int(3)]), "9", "{src}");
    }
}

#[law]
fn cell_transfer_through_residual_bindings_preserves_identity() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    for expr in [
        "(first c x)",
        "(let ((y x)) c)",
        "(let ((d (cell x))) (let ((y (cell-get d))) c))",
        "(with-return (fn (k) c))",
        "(let-values ((a) c) a)",
        "(let ((va (call* va-pack (...)))) c)",
        "(let-values ((ok y) (pcall (fn () x))) c)",
    ] {
        let src = format!(r#"
            (define (first a b) a)
            (define (run x)
              (let ((c (cell x)))
                (let ((pair (list {expr} x)))
                  (cell-set! c 9)
                  (cell-get (get pair 1)))))"#);
        let (code, f) = specialize(&mut vm, qc, &src, "run", &[true], &[]);
        assert_eq!(run(&mut vm, f, &[Value::int(3)]), "9", "{expr}: {code}");
    }
}

#[law]
fn cell_transfer_across_memoized_call_preserves_identity() {
    let src = r#"
        (define MEMOIZED '("store"))
        (define (store c x) (cell-set! c x))
        (define (forward c x) (store c x))
        (define (run x)
          (let ((c (cell 1 "local" #t)))
            (forward c x)
            (cell-get c)))"#;
    let (mut vm, qc) = vm_with_mix().unwrap();
    let (_, f) = specialize(&mut vm, qc, src, "run", &[true], &[]);
    assert_eq!(run(&mut vm, f, &[Value::int(7)]), "7");
}

#[law]
fn cell_transfer_through_projection_preserves_identity() {
    let src = r#"
        (define MEMOIZED '("store"))
        (define (store c x) (cell-set! c x))
        (define (select env) (get (get env 2) 1))
        (define (run x)
          (let ((c (cell 1 "local" #t)))
            (let ((env (list "data" (list c))))
              (store (select env) x)
              (cell-get c))))"#;
    let (mut vm, qc) = vm_with_mix().unwrap();
    let (_, f) = specialize(&mut vm, qc, src, "run", &[true], &[]);
    assert_eq!(run(&mut vm, f, &[Value::int(7)]), "7");
}

#[law]
fn cell_transfer_through_static_producer_tracks_the_selected_field() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    let producer = r#"
        (define (make slot n) (let ((row (list n (list slot)))) row))
        (define (frame c) (make c 5))"#;
    let src = format!(r#"{producer}
        (define (run x)
          (let ((c (cell 1)))
            (let ((env (frame c)))
              (+ x (get env 1)))))"#);
    let (code, f) = specialize(&mut vm, qc, &src, "run", &[true], &[]);
    assert_eq!(run(&mut vm, f, &[Value::int(7)]), "12");
    assert!(!code.contains("(get ") && !code.contains("(list "), "{code}");
    let src = format!(r#"{producer}
        (define (run x)
          (let ((c (cell 1)))
            (let ((env (frame c)))
              (let ((pair (list (get (get env 2) 1) x)))
                (cell-set! c 9)
                (cell-get (get pair 1))))))"#);
    let (_, f) = specialize(&mut vm, qc, &src, "run", &[true], &[]);
    assert_eq!(run(&mut vm, f, &[Value::int(7)]), "9");
}

#[law]
fn cell_transfer_through_changed_formal_keeps_runtime_identity() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    let src = r#"
        (define (replace a b) (set! a b) (list a 3))
        (define (run x)
          (let ((c (cell 1)))
            (let ((pair (list (get (replace 5 c) 1) x)))
              (cell-set! c 9)
              (cell-get (get pair 1)))))"#;
    let (_, f) = specialize(&mut vm, qc, src, "run", &[true], &[]);
    assert_eq!(run(&mut vm, f, &[Value::int(7)]), "9");
}

#[law]
fn cell_transfer_keeps_unrelated_fields_static() {
    let src = r#"
        (define (run x)
          (let ((c (cell 1)))
            (let ((env (list c (list 5))))
              (+ x (get (get env 2) 1)))))"#;
    let (mut vm, qc) = vm_with_mix().unwrap();
    let (code, f) = specialize(&mut vm, qc, src, "run", &[true], &[]);
    assert_eq!(run(&mut vm, f, &[Value::int(7)]), "12");
    assert!(!code.contains("(get "), "static field lookup survived: {code}");
}

#[law]
fn literal_results_keep_initializer_effects_and_later_assignments() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    let src = r#"
        (define (choose key x)
          (if (= key "m") x 0))
        (define (run x)
          (let ((v (do (global-set! "effect" x) 7)))
            (set! v (+ x 1))
            (choose (let ((ignored (global-set! "effect" (+ (global-get "effect") 1)))) "m")
                    (+ v (global-get "effect")))))"#;
    let (text, f) = specialize(&mut vm, qc, src, "run", &[true], &[]);
    assert_eq!(run(&mut vm, f, &[Value::int(3)]), "8", "{text}");
    assert!(!text.contains("(= ") && !text.contains("(if "), "{text}");
}

#[law]
fn unfolded_arguments_snapshot_mutable_values_before_later_writes() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    for src in [
        r#"(define (first a b) a)
           (define (run x)
             (global-set! "arg-state" x)
             (first (global-get "arg-state") (global-set! "arg-state" 42)))"#,
        "(define (first a b) a) (define (run x) (first x (set! x 42)))",
        r#"(define (run x) (let ((v (do (global-set! "arg-state" x) x))) (set! x 42) v))"#,
        "(define (capture a) (fn () a)) (define (run x) (let ((f (capture x))) (set! x 42) (f)))",
    ] {
        let (code, f) = specialize(&mut vm, qc, src, "run", &[true], &[]);
        assert_eq!(run(&mut vm, f, &[Value::int(3)]), "3", "{src}\n{code}");
    }
}

#[law]
fn resolver_splits_local_tuple_fields_in_evaluation_order() {
    let src = r#"
        (define (run x)
          (let ((t (list (global-set! "tuple-state" x)
                         (global-get "tuple-state")
                         (global-set! "tuple-state" (+ x 1))
                         7)))
            (if (= (get t 4) 7)
                (+ (+ (get t 2) (get t 2)) (global-get "tuple-state"))
                0)))"#;
    let (mut vm, qc) = vm_with_mix().unwrap();
    let (code, f) = specialize(&mut vm, qc, src, "run", &[true], &[]);
    assert_eq!(run(&mut vm, f, &[Value::int(3)]), "10");
    assert!(!code.contains("(get ") && !code.contains("(list ") && !code.contains("(if "), "{code}");
}

#[law]
fn resolver_captures_fields_once_and_preserves_object_identity() {
    let src = r#"
        (define (run x)
          (let ((t (list x (table))))
            (let ((read (fn () (get t 1))))
              (set! x 42)
              (put! (get t 2) 1 (read))
              (get (get t 2) 1))))"#;
    let (mut vm, qc) = vm_with_mix().unwrap();
    let (code, f) = specialize(&mut vm, qc, src, "run", &[true], &[]);
    assert_eq!(run(&mut vm, f, &[Value::int(3)]), "3", "{code}");
    assert!(!code.contains("(list "), "{code}");
}

#[law]
fn resolver_keeps_escaping_and_reassigned_tuples() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    for (body, want) in [
        ("(let ((a t)) (put! a 2 x) (get t 2))", "2"),
        ("(set! t (list x 5)) (get t 2)", "5"),
        ("(let ((write (fn (a) (put! a 2 6)))) (write t) (get t 2))", "6"),
        ("(get t x)", "7"),
    ] {
        let src = format!("(define (run x) (let ((t (list x 7))) {body}))");
        let (code, f) = specialize(&mut vm, qc, &src, "run", &[true], &[]);
        assert_eq!(run(&mut vm, f, &[Value::int(2)]), want, "{src}\n{code}");
    }
}

#[law]
fn resolver_exposes_fields_through_accessors() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    for accessor in ["(define (second xs) (get xs 2))", "(define second (fn (xs) (get xs 2)))"] {
        let src = format!(r#"
            (define (run x)
              (let ((c (cell x)))
                (let ((t (list c 7)))
                  (+ (second t) (cell-get c)))))
            {accessor}"#);
        let (code, f) = specialize(&mut vm, qc, &src, "run", &[true], &[]);
        assert_eq!(run(&mut vm, f, &[Value::int(4)]), "11", "{code}");
        assert!(!code.contains("(get ") && !code.contains("(list "), "{code}");

        let src = format!("{accessor} (define (run x) (second (list x 7)))");
        let (code, f) = specialize(&mut vm, qc, &src, "run", &[true], &[]);
        assert_eq!(run(&mut vm, f, &[Value::int(4)]), "7", "{code}");
        assert!(!code.contains("(get ") && !code.contains("(list "), "{code}");
    }
}

#[law]
fn resolver_exposes_fields_through_tuple_constructors() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    for constructor in [
        "(define (pair a b) (list a b))",
        "(define pair (fn (a b) (list a b)))",
    ] {
        for body in [
            "(get (pair x 7) 2)",
            "(let ((t (pair x 7))) (second t))",
        ] {
            let src = format!("{constructor} (define (second t) (get t 2)) (define (run x) {body})");
            let (code, f) = specialize(&mut vm, qc, &src, "run", &[true], &[]);
            assert_eq!(run(&mut vm, f, &[Value::int(4)]), "7", "{code}");
            assert!(!code.contains("(list ") && !code.contains("(get "), "{code}");
        }
    }
    let ordered = "(define (pair a b) (list a b))
        (define (run x)
          (let ((old (get (pair x (set! x (+ x 1))) 1)))
            (+ (* old 10) x)))";
    let (code, f) = specialize(&mut vm, qc, ordered, "run", &[true], &[]);
    assert_eq!(run(&mut vm, f, &[Value::int(4)]), "45", "{code}");
    for producer in [
        "(define (pair a b) (list b a))",
        "(define (pair a b) (list a a))",
        "(define (list a b) (assoc (table) 2 a)) (define (pair a b) (list a b))",
    ] {
        let src = format!("{producer} (define (run x) (get (pair x 7) 2))");
        let (code, f) = specialize(&mut vm, qc, &src, "run", &[true], &[]);
        assert_eq!(run(&mut vm, f, &[Value::int(4)]), "4", "{code}");
    }
}

#[law]
fn resolver_accessors_read_after_writes_and_respect_shadowing() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    for (program, want) in [
        ("(define (run x) (let ((t (list 0 x)) (alias t)) (put! alias 2 (+ x 1)) (second t)))", "5"),
        ("(define (run x) (let ((second (fn (t) (get t 1)))) (second (list x 7))))", "4"),
        ("(define (get t k) 9) (define (run x) (second (list x 7)))", "9"),
        ("(define (run x) (let ((get (fn (t k) 9))) (second (list x 7))))", "7"),
    ] {
        let src = format!("(define (second xs) (get xs 2)) {program}");
        let (code, f) = specialize(&mut vm, qc, &src, "run", &[true], &[]);
        assert_eq!(run(&mut vm, f, &[Value::int(4)]), want, "{src}\n{code}");
    }
}

#[law]
fn resolver_projects_nonescaping_literal_tuple_fields() {
    let src = "(define (run x) (get (list 4 x 8) 2))";
    let (mut vm, qc) = vm_with_mix().unwrap();
    let (code, f) = specialize(&mut vm, qc, src, "run", &[true], &[]);
    assert_eq!(run(&mut vm, f, &[Value::int(23)]), "23");
    assert!(!code.contains("(get ") && !code.contains("(list "), "{code}");
}

#[law]
fn resolver_tuple_projection_preserves_effects_and_cell_aliases() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    let effects = r#"
        (define (run x)
          (+ (get (list (global-set! "tuple-touch" 5) x) 2)
             (global-get "tuple-touch")))"#;
    let (effect_code, effect_fn) = specialize(&mut vm, qc, effects, "run", &[true], &[]);
    assert_eq!(run(&mut vm, effect_fn, &[Value::int(7)]), "12");
    assert!(effect_code.contains("tuple-touch"), "{effect_code}");
    assert!(!effect_code.contains("(get ") && !effect_code.contains("(list "), "{effect_code}");

    let alias = r#"
        (define (run x)
          (let ((c (cell x)))
            (let ((selected (get (list 0 c) 2)))
              (if (= selected c) (cell-get c) 0))))"#;
    let (alias_code, alias_fn) = specialize(&mut vm, qc, alias, "run", &[true], &[]);
    assert_eq!(run(&mut vm, alias_fn, &[Value::int(3)]), "3");
    assert!(!alias_code.contains("(get "), "selected tuple field should be normalized: {alias_code}");
}

#[law]
fn resolver_snapshots_immediate_fields_before_later_writes() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    let src = r#"
        (define (run x)
          (let ((c (cell x)))
            (let ((v (get (list (cell-set! c (+ (cell-get c) 1))
                                (cell-get c)
                                (cell-set! c (* (cell-get c) 2))) 2)))
              (+ (* v 10) (cell-get c)))))"#;
    let (code, f) = specialize(&mut vm, qc, src, "run", &[true], &[]);
    assert_eq!(run(&mut vm, f, &[Value::int(3)]), "48", "{code}");
    assert!(!code.contains("(get ") && !code.contains("(list "), "{code}");
}

#[law]
fn resolver_does_not_project_through_shadowed_list() {
    let src = r#"
        (define (list a b)
          (let ((t (table))) (put! t 1 a) (put! t 2 b) t))
        (define (run x) (get (list 1 x) 2))"#;
    let (mut vm, qc) = vm_with_mix().unwrap();
    let (code, f) = specialize(&mut vm, qc, src, "run", &[true], &[]);
    assert_eq!(run(&mut vm, f, &[Value::int(31)]), "31");
    assert!(code.contains("table") || code.contains("put!"), "shadowed list call was projected: {code}");
}

#[law]
fn cell_transfer_preserves_iterator_state_and_control() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    let src = "(define (run x)
                 (let ((state (cell x)) (ctl (cell 9)))
                   (forin (v) ((fn (s k) (cell-set! s (cell-get k)) nil) state ctl) nil)
                   (cell-get state)))";
    let (code, f) = specialize(&mut vm, qc, src, "run", &[true], &[]);
    assert_eq!(run(&mut vm, f, &[Value::int(3)]), "9", "{code}");
}

#[law]
fn cell_transfer_lifts_every_return_operand() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    let src = "(define (run x) (let ((c (cell x))) (with-return (fn (k) (call* throw k c x c)))))";
    let (code, f) = specialize(&mut vm, qc, src, "run", &[true], &[]);
    let out = vm.call(f, &[Value::int(7)]).unwrap();
    assert_eq!(out.len(), 3, "{code}");
    assert_eq!(out[0], out[2], "{code}");
    assert_eq!(vm.get(out[0], Value::int(1)), out[1], "{code}");
}

#[law]
fn cell_transfer_lifts_entry_result_without_dynamic_parameters() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    let src = "(define (run) (let ((c (cell 7))) c))";
    let (code, f) = specialize(&mut vm, qc, src, "run", &[], &[]);
    let out = vm.call(f, &[]).unwrap()[0];
    assert_eq!(vm.get(out, Value::int(1)), Value::int(7), "{code}");
}

#[law]
fn cell_transfer_lifts_function_result() {
    let src = "(define (run x) (let ((c (cell x))) (let ((f (fn () c))) (let ((out (f))) (cell-set! c 9) (cell-get out)))))";
    let (mut vm, qc) = vm_with_mix().unwrap();
    let (_, f) = specialize(&mut vm, qc, src, "run", &[true], &[]);
    assert_eq!(run(&mut vm, f, &[Value::int(3)]), "9");
}

pub(super) static QC_INTERP: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| sources(QC.source).unwrap());

/// Guest programs for qc-interp, with their values.
pub(super) const QC_PROGRAMS: &[(&str, &str)] = &[
    ("(define (fib n) (if (< n 2) n (+ (fib (- n 1)) (fib (- n 2))))) (fib 20)", "6765"),
    ("(define (sum n) (let ((i 0) (s 0)) (while (< i n) (set! s (+ s i)) (set! i (+ i 1))) s)) (sum 100)", "4950"),
    ("(define (counter) (let ((n 0)) (fn () (set! n (+ n 1)) n))) (let ((c (counter))) (c) (c) (c))", "3"),
    ("(let ((t (table))) (put! t \"x\" 4) (put! t 1 5) (* (get t \"x\") (get t 1)))", "20"),
    ("(cond ((and #t (not (= 1 2))) \"yes\") (else \"no\"))", "yes"),
    ("(define (pick x) (cond ((< x 0) 'neg) ((= x 0) 'zero) (else 'pos))) (.. (pick -1) (pick 0) (pick 3))", "negzeropos"),
    ("(or nil #f 7)", "7"),
    ("(define (loop n acc) (if (= n 0) acc (loop (- n 1) (+ acc 2)))) (loop 1000 0)", "2000"),
    ("(define (sum-for n) (let ((s 0)) (for (i 1 n) (set! s (+ s i))) s)) (sum-for 10)", "55"),
    ("(define (typed n) (let ((s 0)) (for (i 1 n) (set! s (int+ (int* i 2) 1))) s)) (typed 3)", "7"),
    ("(define (stop n) (let ((s 0)) (while (< s n) (set! s (+ s 1)) (if (= s 3) (break))) s)) (stop 10)", "3"),
    ("(define (many a ...) (return* a (get-va 0) (va-from 1))) (many 1 2 3 4)", "1"),
    ("(letrec* ((even (fn (n) (if (= n 0) #t (odd (- n 1))))) (odd (fn (n) (if (= n 0) #f (even (- n 1)))))) (even 20))", "true"),
    ("(define (pair x) (return x (+ x 1))) (let-values ((a b) (pair 3)) (+ a b))", "7"),
];

fn annotate(vm: &mut Vm, src: &str, entry: &str, division: &[bool]) -> Value {
    pinned(vm, |vm, r| project::annotate(vm, r, src, entry, division))
}

pub(super) fn generate(vm: &mut Vm, f: Value, sval: Value, prefix: &str) -> Value {
    pinned(vm, |vm, r| project::generate(vm, r, f, sval, prefix))
}

/// Residual program data compiled and run: the entry function it returns.
pub(super) fn load_residual(vm: &mut Vm, qc: Value, residual: Value) -> Value {
    let text = text(vm, residual);
    let proto = compile_projected(vm, qc, residual, "residual").unwrap_or_else(|e| panic!("{e}\n{text}"));
    let f = boot::run(vm, proto).unwrap_or_else(|e| panic!("{e}\n{text}"))[0];
    vm.root_forever(f);
    f
}

/// The third projection: mix specialized to itself is cogen; cogen of qc-interp is the second
/// projection's compiler, and cogen of the specializer is cogen again.
#[law]
fn third_projection_is_cogen() {
    let gaps = third_projection_gaps();
    assert!(gaps.is_empty(), "the third projection fails:\n{}", gaps.iter().map(|(_, m)| m.as_str()).collect::<Vec<_>>().join("\n"));
}

/// The third projection's failures, each tagged with the interpreter it concerns ("cogen" for
/// mix's own fixed point, which every front end shares).
pub(super) fn third_projection_gaps() -> Vec<(&'static str, String)> {
    let mut gaps = Vec::new();
    let (mut vm, _) = vm_with_mix().unwrap();
    let cogen = project::cogen(&crate::qc::algebra::source).unwrap().blocks;
    let cogen_f = pinned(&mut vm, |vm, r| project::load_blocks(vm, r, &cogen, "cogen"));
    load_source(&mut vm, &QC_INTERP, "qc-interp").unwrap();
    let ann_int = annotate(&mut vm, &QC_INTERP, "qi-run", &[false]);
    let ann_spec = annotate(&mut vm, &sources(SPEC).unwrap(), "specialize", &[false, true, true]);
    let p2 = generate(&mut vm, cogen_f, ann_int, "qcc");
    let again = pinned(&mut vm, |vm, _| Ok(generate(vm, cogen_f, ann_spec, "cogen")));
    let again_text = project::raised_text(&mut vm, again).unwrap();
    let again = pinned(&mut vm, |vm, _| data(vm, &again_text));
    if !cogen.ends_with(&again_text) {
        gaps.push(("cogen", "cogen(spec) is not cogen".to_string()));
    }
    for (name, r, t) in [("compiler", p2, text(&mut vm, p2)), ("cogen", again, again_text)] {
        if !is_block_program(&mut vm, r) {
            gaps.push(("cogen", format!("{name} is not a Block program")));
        }
        if t.contains("(quote ((") {
            gaps.push(("cogen", format!("{name} quotes a nested Block: code is data, unencoded")));
        }
    }
    for interp in project::INTERPRETERS {
        let name = interp.name;
        let by_cogen = crate::big_stack().spawn(move || project::compiler(interp, &crate::qc::algebra::source)).expect("spawn");
        let by_mix = crate::big_stack().spawn(move || project::mixed_compiler(interp, &crate::qc::algebra::source)).expect("spawn");
        match (by_cogen.join().unwrap(), by_mix.join().unwrap()) {
            (Ok(a), Ok(b)) if a.blocks != b.blocks => gaps.push((name, format!(
                "cogen({name}-interp) differs from mix's compiler ({} vs {} bytes)", a.blocks.len(), b.blocks.len()))),
            (Ok(_), Ok(_)) => {}
            (Err(e), _) => gaps.push((name, format!("cogen({name}-interp): {e}"))),
            (_, Err(e)) => gaps.push((name, format!("mix({name}-interp): {e}"))),
        }
    }
    gaps
}

fn is_block_program(vm: &mut Vm, prog: Value) -> bool {
    call(vm, "block-program?", &[prog]).unwrap().truthy()
}

/// Closure: a residual is a Block program, and mix takes it again as a subject program, giving
/// the same program back.
#[law]
fn residuals_are_blocks_mix_takes_again() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    load_source(&mut vm, &QC_INTERP, "qc-interp").unwrap();
    for &(src, want) in QC_PROGRAMS {
        let prog = data(&mut vm, src).unwrap();
        let (text1, _) = specialize(&mut vm, qc, &QC_INTERP, "qi-run", &[false], &[prog]);
        let r = data(&mut vm, &text1).unwrap();
        assert!(is_block_program(&mut vm, r), "{text1}");
        let (text2, f) = specialize(&mut vm, qc, &text1, entry_of(&text1), &[], &[]);
        assert_eq!(run(&mut vm, f, &[]), want, "{text2}");
    }
}

/// Discovery keeps the caller's frontier intact and checks every occurrence of a name.
#[law]
fn memo_discovery_preserves_inputs_and_rejects_collisions() {
    let (mut vm, _) = vm_with_mix().unwrap();
    vm.rooted(|vm, roots| {
        let records = data(vm, "((f () name (f)) (f () name (f))) ((f () name (f)) (g () name (g)))").unwrap();
        let records = roots.push(vm, records);
        let seen = vm.table();
        let seen = roots.push(vm, seen);
        let next = vm.table();
        let next = roots.push(vm, next);
        let discover = |vm: &mut Vm, index| {
            let ps = vm.items(records)[index];
            call(vm, "reached-from", &[ps, Value::int(1), seen, next])
        };
        let result = discover(vm, 0).unwrap();
        let pending = vm.get(result, Value::int(1));
        assert_eq!(vm.raw_len(pending), Some(1));
        assert_eq!(vm.raw_len(next), Some(0));
        let name = vm.string(b"name");
        assert!(vm.get(seen, name).is_nil());
        let error = discover(vm, 1).unwrap_err();
        assert!(error.contains("two program points are named name"), "{error}");
    });
}

/// Stable facts: a constant, a method's implementation and a field's slot in a shape, set before
/// specializing.
const STABLE_FACTS: &str = "(define PI 3)
(define (dog-speak o) (.. \"woof \" o))
(define (cat-speak o) (.. \"meow \" o))
(define Animal (table)) (put! Animal \"speak\" \"dog-speak\")
(define Point (table)) (put! Point \"x\" 1) (put! Point \"y\" 2)";

/// T7, invalidation: a residual folds stable facts under a dependency; changing a fact after
/// specializing on it reverts its dependents to their generic versions, so behaviour stays exact.
#[law]
fn stable_facts_fold_and_invalidate() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    load_source(&mut vm, STABLE_FACTS, "facts").unwrap();
    let cases: &[(&str, &str, &str, &str, &str, &str)] = &[
        ("area", "(define (area r) (* (stable \"PI\") (* r r)))", "(* 3 (* %1 %1))", "12",
         "(stable-set! \"PI\" 4)", "16"),
        ("speak", "(define (speak o) ((global-get (stable-field \"Animal\" \"speak\")) o))", "(dog-speak %1)",
         "woof 2", "(stable-put! \"Animal\" \"speak\" \"cat-speak\")", "meow 2"),
        ("px", "(define (px p) (get p (stable-field \"Point\" \"x\")))", "(get %1 1)", "2",
         "(stable-put! \"Point\" \"x\" 2)", "3"),
    ];
    let point = data(&mut vm, "2 3").unwrap();
    vm.root_forever(point);
    for &(entry, src, folded, before, change, after) in cases {
        let (text, f) = specialize(&mut vm, qc, src, entry, &[true], &[]);
        assert!(text.contains(folded) && text.contains("depend!"), "{text}");
        let arg = if entry == "px" { point } else { Value::int(2) };
        assert_eq!(run(&mut vm, f, &[arg]), before, "{text}");
        load_source(&mut vm, change, "change").unwrap();
        let reverted = vm.get_global(entry_of(&text));
        assert_eq!(run(&mut vm, reverted, &[arg]), after, "{text}");
    }
}

/// T8, guard once: a kind test on a variable is a fact for the region it dominates, so each
/// dynamic fact is checked at most once there, and the refuted test folds away too.
#[law]
fn a_guard_is_proved_once_per_region() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    let src = "(define (as-int x) (if (= (kind x) \"int\") x 0))
               (define (f x) (if (= (kind x) \"int\") (+ (as-int x) (as-int x)) (if (= (kind x) \"int\") 1 2)))";
    let (text, f) = specialize(&mut vm, qc, src, "f", &[true], &[]);
    assert_eq!(text.matches("(kind %1)").count(), 1, "{text}");
    let t = entry_of(&text);
    assert_eq!(text, format!("(define ({t} %1) (if (= (kind %1) \"int\") (int+ %1 %1) 2))\n{t}\n"));
    assert_eq!(run(&mut vm, f, &[Value::int(5)]), "10");
    let s = vm.string(b"s");
    assert_eq!(run(&mut vm, f, &[s]), "2");
}

/// The projections' entry point: cogen(qc-interp) is the second projection's compiler, memoized
/// under its provenance.
#[law]
fn entry_point_prints_the_compiler_cogen_makes() {
    let g = project::compiler(&QC, &crate::qc::algebra::source).unwrap();
    assert_eq!(g.provenance.interpreter, "qc");
    assert_eq!(project::compiler(&QC, &crate::qc::algebra::source).unwrap().blocks, g.blocks, "memoized by provenance");
}

/// Bound on a generated compiler's size: cogen(interp) is at most this many times its
/// interpreter's sources. A blowup in mix's residual code fails here instead of hiding.
const SIZE_RATIO: usize = 9;

/// The second projection stays proportional to its interpreter: bytes(cogen(interp)) <=
/// SIZE_RATIO * bytes(interp sources).
#[law]
fn generated_compiler_size_is_proportional_to_its_interpreter() {
    for interp in [&QC, &project::LUA_INTERP] {
        let src = sources(interp.source).unwrap().len();
        let made = project::compiler(interp, &crate::qc::algebra::source).unwrap().blocks.len();
        assert!(made <= SIZE_RATIO * src, "cogen({}) is {made} bytes, over {SIZE_RATIO} x {src}", interp.name);
    }
}

/// Raised copies disappear without moving reads across a write or changing quoted data.
#[law]
fn raised_copies_respect_writes_and_literals() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    for (body, expected) in [
        (r#"(let ((%2 %1)) (.. "%2" %2))"#, "%25"),
        ("(let ((%2 %1)) (do (set! %1 9) %2))", "5"),
        ("(let ((%2 %1)) (do (set! %2 9) %1))", "5"),
        ("(let ((%2 %1)) (do ((fn () (set! %1 9))) %2))", "5"),
        ("(let ((%2 #f)) (if %2 1 2))", "2"),
    ] {
        let src = format!("(define (entry %1) {body}) entry");
        let forms = data(&mut vm, &src).unwrap();
        let residual = pinned(&mut vm, |vm, r| project::raised(vm, r, forms));
        let code = text(&mut vm, residual);
        if !body.contains("set!") {
            assert!(!code.contains("(let "), "{code}");
        }
        let f = load_residual(&mut vm, qc, residual);
        assert_eq!(run(&mut vm, f, &[Value::int(5)]), expected, "{code}");
    }
}

/// A float division stays typed through an immutable let, allowing a following division to
/// specialize too. Nested division carries the same fact directly in residual code.
#[law]
fn division_results_propagate_numeric_facts() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    for expr in ["(/ (/ i 2) 3)", "(let ((q (/ i 2))) (/ q 3))"] {
        let src = format!("(define (nested n) (let ((s 0)) (for (i 1 n) (set! s {expr})) s))");
        let (text, f) = specialize(&mut vm, qc, &src, "nested", &[true], &[]);
        assert_eq!(text.matches("(float/").count(), 2, "{text}");
        assert_eq!(super::jones::residues(&text).total, 0, "{text}");
        let result = vm.call(f, &[Value::int(12)]).unwrap()[0];
        assert_eq!(result.as_float(), 2.0, "{text}");
    }
}
}
