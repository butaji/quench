(sig put2 (-> (block) int))
(sig use (-> (Ints) int))
(define (use t) (begin (put2 t) (%load t 0)))
(use (%alloc 1))
