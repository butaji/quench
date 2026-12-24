(after openings/snoc.qc)
(define (rev-slow xs acc) (if (%null? xs) acc (rev-slow (%cdr xs) (snoc acc (%car xs)))))
(rev-slow (quote (1 2 3)) (quote ()))
