(define (f x) (case x ((a b) 1) ((b) 2) (else 3)))
(f (quote b))
