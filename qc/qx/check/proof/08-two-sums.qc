(define (two i a b) (if (%le i 20000) (two (%add i 1) (%add a i) (%add b a)) b))
(two 1 0 0)
