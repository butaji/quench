(define (go b) (each-of (fn (x) (fill1 x 5)) (list b)))
(go (%alloc 1))
