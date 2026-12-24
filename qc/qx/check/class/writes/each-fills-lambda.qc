(after openings/writes-fills.qc)
(define (each f xs) (if (%null? xs) 0 (begin (f (%car xs)) (each f (%cdr xs)))))
(define (go b) (each (fn (x) (fill1 x 5)) (list b)))
(go (fill-block 1 0))
