(define (f a b) (%add a b))
(define (g x) ((fn (h) (h x 1)) f))
(g 1)
