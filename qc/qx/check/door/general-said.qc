(data Box (Box (v int)))
(define (carried x n) (-> (a int) (pair a nil)) (if (%lt n 1) (%cons x (quote ())) (carried x (%sub n 1))))
(define (say n) (-> (int) int) (begin (carried 1 n) (carried 1.5 n) (carried "a" n) (carried (quote ()) n) (carried (Box n) n) (carried (fn (y) y) n) (carried (list 1 2) n) 0))
(say 3)
