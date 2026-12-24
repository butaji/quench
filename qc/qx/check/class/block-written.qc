(after openings/block.qc)
(sig put2 (-> (block) int))
(define (use t) (begin (put2 t) (%load t 0)))
(use (fill-block 1 0))
