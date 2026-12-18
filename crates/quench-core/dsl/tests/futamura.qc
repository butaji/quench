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

; Effects: a primitive with static arguments is static only when it is pure. Stores, loads and
; output happen at run time, once, in order, in the residual of the interpreter's target. The
; cell is an argument, so the subjects are data (a cell literal in a subject is not data).
(define fut-cell (alloc 1))
(define fut-mentions (fn (x op) (if (list? x) (any? (fn (y) (fut-mentions y op)) x) (eq x op))))
(define fut-effect (fn (sub)
  (let ((target (mx-mix interp-prog (item sub 1))))
    (check (list 'eff (item sub 0)) (mx-run target (item sub 2)) (item sub 3)))))

(define fut-eff-order '((main (c x)
  (let ((u (store! c 0 7)))
  (let ((w (load c 0)))
  (let ((v (store! c 0 (+ x 1))))
    (+ (* w 10) (load c 0))))))))
(define fut-eff-drop '((main (c x) (let ((u (store! c 0 9))) 4))))
(define fut-eff-dup '((main (c x) (twice (store! c 0 (+ (load c 0) 1))))
  (twice (y) (+ y y))))
(define fut-eff-print '((main (c x) (let ((u (out! (num->bytes 65)))) x))))

(store! fut-cell 0 0)
(fut-effect (list 'order fut-eff-order (list (list fut-cell 5)) 76))
(check 'eff-order-cell (load fut-cell 0) 6)
(fut-effect (list 'drop fut-eff-drop (list (list fut-cell 3)) 4))
(check 'eff-drop-cell (load fut-cell 0) 9)
(store! fut-cell 0 0)
(fut-effect (list 'dup fut-eff-dup (list (list fut-cell 0)) 2))
(check 'eff-dup-cell (load fut-cell 0) 1)
(check 'eff-print-emitted (fut-mentions (mx-mix interp-prog fut-eff-print) 'out!) true)
(fut-effect (list 'print fut-eff-print (list (list fut-cell 3)) 3))
; Direct mix (static x, dynamic y): the effects of the residual are kept, not folded.
(define fut-direct (fn (prog x y want)
  (let ((res (mx-mix prog x)))
    (check (list 'eff-direct (item (item prog 0) 0)) (mx-run res (list y)) want))))
(check 'eff-direct-print (fut-mentions (mx-mix '((main (x y) (let ((u (out! (num->bytes 65)))) (+ x y)))) 3) 'out!) true)
(fut-direct '((main (x y) (let ((u (out! (num->bytes 65)))) (+ x y)))) 3 4 7)
(check 'eff-direct-dlet (fut-mentions (mx-mix '((main (x y) (let ((u (store! y 0 9))) 4))) 3) 'store!) true)
(check 'eff-direct-store (fut-mentions (mx-mix '((main (x y) (let ((c (alloc 1))) (let ((u (store! c 0 x))) (+ (load c 0) y))))) 3) 'store!) true)
(fut-direct '((main (x y) (let ((c (alloc 1))) (let ((u (store! c 0 x))) (+ (load c 0) y))))) 3 4 7)

(define fut-compiler (mx-mix mix-prog interp-prog))
(define fut-p2 (fn (sub)
  (check (list 'p2 (item sub 0)) (mx-run-c fut-compiler (list (item sub 1))) (mx-mix interp-prog (item sub 1)))))

(fut-p2 (item fut-subjects 0))
(fut-p2 (item fut-subjects 1))
(fut-p2 (item fut-subjects 2))

(define fut-cogen (mx-mix mix-prog mix-prog))
(check 'p3 (mx-run-c fut-cogen (list interp-prog)) fut-compiler)

; Purity is derived: kernel rows by prim-info, QuenchCode globals by their bodies, effects never.
(check 'pure-cons (mx-pure? 'cons) true)
(check 'pure-store (mx-pure? 'store!) false)
(define fut-fold (mx-mix '((main (x y) (+ (first (cons x (quote (9)))) y))) 3))
(check 'fold-no-cons (fut-mentions fut-fold 'cons) false)
(check 'fold-result (mx-run fut-fold (list 4)) 7)
