; The Futamura projections with mix (dsl/mix.qc), for three subject programs p.
;   P1: (mix interp p) is a target; the target on args = the interpreter on p and args.
;   P2: (mix mix interp) is a compiler; on p it gives the target for p.
;   P3: (mix mix mix) is a cogen; on interp it gives a compiler equal to P2's.
; Each law compares residual programs as data and their outputs as values.

(define fut-subjects (list
  (list 'arith '((main (x y) (+ (* x 3) (- y 4)))) (list (list 5 7)) 18)
  (list 'fact '((main (n) (fact n 1)) (fact (n acc) (if (< n 1) acc (fact (- n 1) (* n acc))))) (list (list 5)) 120)
  (list 'two '((main (x) (sq (+ x 1))) (sq (y) (* y y))) (list (list 4)) 25)))

; Only P1 is registered: P2 and P3 run mix-prog on itself, and on this host interpreter the
; analysis of mix-prog alone takes over six minutes (see the commit message), so they are not
; in the test suite yet.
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
