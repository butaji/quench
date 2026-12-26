(define (f a b) (%sub a b))
(define (g x) ((fn (h) (h x 1)) f))
(g 1)
