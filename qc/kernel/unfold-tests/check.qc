; check.qc: the checks of qc/kernel/unfold.qc. Run: qx kq-surf qc/kernel/lib/table.qc qc/kernel/lib/list.qc qc/kernel/unfold.qc qc/kernel/unfold-tests/check.qc
; The result is one #t per check, in order: (a) the helper and recursion shape, (b) shadowing, (c) arguments
; evaluated once and in order, and the simple-argument substitutions.
(define (check got want) (tbl-equal? got want))
(list
  ; (a) inc unfolds inside f; f is recursive and is not unfolded
  (check (unfold (quote (let ((inc (fn (x) (%add x 1))) (f (fn (n) (if (%eq n 0) 0 (f (inc n)))))) (f 3))))
         (quote (let ((inc (fn (x) (%add x 1))) (f (fn (n) (if (%eq n 0) 0 (f (%add n 1)))))) (f 3))))
  ; (b) g's free y is rebound by the fn: not unfolded there
  (check (unfold (quote (let ((g (fn (x) (%add x y))) (y 1)) (fn (y) (g 2)))))
         (quote (let ((g (fn (x) (%add x y))) (y 1)) (fn (y) (g 2)))))
  ; (b) the same call outside the rebinding unfolds
  (check (unfold (quote (let ((g (fn (x) (%add x y))) (y 1)) (g 2))))
         (quote (let ((g (fn (x) (%add x y))) (y 1)) (%add 2 y))))
  ; (c) a non-simple argument is bound once, to a fresh name
  (check (unfold (quote (let ((dbl (fn (x) (%add x x)))) (dbl (%write 1 7)))))
         (quote (let ((dbl (fn (x) (%add x x)))) (let ((x%u (%write 1 7))) (%add x%u x%u)))))
  ; (c) two arguments are bound in call order
  (check (unfold (quote (let ((f (fn (a b) (%sub b a)))) (f (%write 1 1) (%write 1 2)))))
         (quote (let ((f (fn (a b) (%sub b a)))) (let ((a%u (%write 1 1)) (b%u (%write 1 2))) (%sub b%u a%u)))))
  ; simple arguments are substituted, not bound
  (check (unfold (quote (let ((k (fn (x) (%add x 1)))) (k 5))))
         (quote (let ((k (fn (x) (%add x 1)))) (%add 5 1))))
  (check (unfold (quote (let ((k (fn (x) (%add x 1)))) (fn (z) (k z)))))
         (quote (let ((k (fn (x) (%add x 1)))) (fn (z) (%add z 1)))))
  ; a parameter in head position takes a function name, which unfolds at the call
  (check (unfold (quote (let ((app (fn (h x) (h x))) (inc (fn (y) (%add y 1)))) (app inc 4))))
         (quote (let ((app (fn (h x) (h x))) (inc (fn (y) (%add y 1)))) (%add 4 1))))
  ; a program's own name with the suffix base is avoided: the fresh name gets one more u
  (check (unfold (quote (let ((f (fn (x) (%add x x)))) (let ((x%u 5)) (f (%add x%u 1))))))
         (quote (let ((f (fn (x) (%add x x)))) (let ((x%u 5)) (let ((x%uu (%add x%u 1))) (%add x%uu x%uu))))))
  ; a body with a quote of a list is not a candidate
  (check (unfold (quote (let ((q (fn (x) (%add x (quote (1 2)))))) (q 1))))
         (quote (let ((q (fn (x) (%add x (quote (1 2)))))) (q 1))))
  ; a call that is not in call position stays
  (check (unfold (quote (let ((inc (fn (x) (%add x 1)))) (%list-of inc))))
         (quote (let ((inc (fn (x) (%add x 1)))) (%list-of inc))))
  ; a helper calling a helper unfolds both levels
  (check (unfold (quote (let ((inc (fn (x) (%add x 1))) (dbl (fn (x) (%mul (inc x) 2)))) (dbl 20))))
         (quote (let ((inc (fn (x) (%add x 1))) (dbl (fn (x) (%mul (%add x 1) 2)))) (%mul (%add 20 1) 2)))))
