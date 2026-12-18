; The Futamura projections for QuenchCode: qc-interp-prog (dsl/qc-interp.qc) specialized by mix (dsl/mix.qc).
; Its own module, so it runs alone: quench-qc --test tests/futamura-qc. Each check names its law; the
; slow ones are P2 on all subjects, P3 (builds the cogen of mix here) and the bootstrap.
; ---- subjects and P1 ----
; A subject is a list of defs with entry main, as mix-prog's subjects. P1: the mix target of a
; subject, run on its arguments, is the subject run by the evaluator (its defs as a do, then main
; applied). P2: the compiler (mix of mix-prog on qc-interp-prog) on a subject is mix of qc-interp
; on it. P3: the cogen run on qc-interp-prog is that compiler. Bootstrap: the compiler on
; qc-interp-prog's own source is mix of qc-interp-prog on itself.
(define fut-qc-direct (fn (prog args)
  (eval (cons 'do (concat (map (fn (d) (list 'define (item d 0) (list 'fn (item d 1) (item d 2)))) prog)
                          (list (cons 'main (map mx-quote args))))))))

(define fut-qc-subjects (list
  (list 'fact '((main (n) (qfact n 1)) (qfact (n acc) (if (< n 1) acc (qfact (- n 1) (* n acc))))) (list 5))
  (list 'fib '((main (n) (qfib n)) (qfib (n) (if (< n 2) n (+ (qfib (- n 1)) (qfib (- n 2)))))) (list 10))
  (list 'loop '((main (n) (qloop n 0)) (qloop (i acc) (if (< i 1) acc (qloop (- i 1) (+ acc i))))) (list 100))
  (list 'do '((main (x) (let ((c (alloc 1))) (do (store! c 0 x) (store! c 0 (+ (load c 0) 1)) (load c 0))))) (list 4))
  (list 'adder '((main (x) (let ((add (qmake-adder x))) (add 5))) (qmake-adder (k) (fn (y) (+ y k)))) (list 7))
  (list 'counter '((main (n) (let ((cell (alloc 1))) (do (store! cell 0 0)
      (let ((inc (fn (k) (store! cell 0 (+ (load cell 0) k))))) (do (inc n) (inc 2) (load cell 0)))))))
    (list 3))
  (list 'map '((main (xs) (qmymap (fn (y) (* y y)) xs))
               (qmymap (f xs) (if (< (len xs) 1) (quote ()) (cons (f (item xs 0)) (qmymap f (slice xs 1 (len xs))))))) (list (list 1 2 3)))
  (list 'gmap '((main (xs) (qmap2 qsq xs)) (qsq (y) (* y y))
                (qmap2 (f xs) (if (< (len xs) 1) (quote ()) (cons (f (item xs 0)) (qmap2 f (slice xs 1 (len xs))))))) (list (list 1 2 3)))
  (list 'gcompose '((main (x) (qapply2 qneg (qapply2 qneg x))) (qneg (y) (- 0 y)) (qapply2 (g v) (g v))) (list 9))))

(define fut-qc-p1 (fn (sub)
  (let ((target (mx-mix qc-interp-prog (item sub 1))))
    (check (list 'qc-p1 (item sub 0)) (mx-run target (list (item sub 2))) (fut-qc-direct (item sub 1) (item sub 2))))))
(map fut-qc-p1 fut-qc-subjects)

(define fut-qc-compiler (mx-mix mix-prog qc-interp-prog))
(define fut-qc-p2 (fn (sub)
  (check (list 'qc-p2 (item sub 0)) (mx-run-c fut-qc-compiler (list (item sub 1))) (mx-mix qc-interp-prog (item sub 1)))))
(map fut-qc-p2 fut-qc-subjects)
(define qc-cogen (mx-mix mix-prog mix-prog))
(check (quote qc-p3) (mx-run-c qc-cogen (list qc-interp-prog)) fut-qc-compiler)
(check 'qc-bootstrap (mx-run-c fut-qc-compiler (list qc-interp-prog)) (mx-mix qc-interp-prog qc-interp-prog))
