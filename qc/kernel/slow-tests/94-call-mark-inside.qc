(define (f x) (if (%lt x 1) 0 (begin (quote apart) (%add x 1))))
(f 2)
