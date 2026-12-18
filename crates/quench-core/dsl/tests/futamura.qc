; The Futamura projections with mix (dsl/mix.qc), run compiled (mx-run-c).
;   P1: (mix interp p) is a target; the target on args = the interpreter on p and args.
;   P2: (mix mix interp) is a compiler; on p it gives P1's target.
;   P3: (mix mix mix) is a cogen; on interp it gives P2's compiler.
; The law: cogen(interp)(p) == mix(mix, interp)(p) == mix(interp, p), and all of them run p as
; the interpreter does. Residual programs are compared as data, results as values.

(define fut-subjects (list
  (list 'arith '((main (x y) (+ (* x 3) (- y 4)))) (list (list 5 7)) 18)
  (list 'fact '((main (n) (fact n 1)) (fact (n acc) (if (< n 1) acc (fact (- n 1) (* n acc))))) (list (list 5)) 120)
  (list 'two '((main (x) (sq (+ x 1))) (sq (y) (* y y))) (list (list 4)) 25)))

(define fut-p1 (fn (sub)
  (let ((target (mx-mix interp-prog (item sub 1))))
    (do
      (check (list 'p1 (item sub 0)) (mx-run target (item sub 2)) (item sub 3))
      (check (list 'p1-interp (item sub 0)) (mx-run interp-prog (list (item sub 1) (item (item sub 2) 0))) (item sub 3))))))

(fut-p1 (item fut-subjects 0))
(fut-p1 (item fut-subjects 1))
(fut-p1 (item fut-subjects 2))

(define fut-compiler (mx-mix mix-prog interp-prog))
(define fut-p2 (fn (sub)
  (check (list 'p2 (item sub 0)) (mx-run-c fut-compiler (list (item sub 1))) (mx-mix interp-prog (item sub 1)))))

(fut-p2 (item fut-subjects 0))
(fut-p2 (item fut-subjects 1))
(fut-p2 (item fut-subjects 2))

(define fut-cogen (mx-mix mix-prog mix-prog))
(check 'p3 (mx-run-c fut-cogen (list interp-prog)) fut-compiler)
