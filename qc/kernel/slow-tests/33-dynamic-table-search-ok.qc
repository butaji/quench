(define (has-key? keys x) (if (mem? x keys) 1 0))
(has-key? (quote (a c)) (quote b))
