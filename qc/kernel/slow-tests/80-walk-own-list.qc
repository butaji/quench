(define (over f acc xs) (if (list-of? xs) (over f (f (%car xs) acc) (%cdr xs)) acc))
(define (list-of? t) (if (%eq? (%kind t) (quote list)) (if (%null? t) #f #t) #f))
(define (nodes t) (if (list-of? t) (over (fn (x n) (%add n (nodes x))) 1 t) 0))
(nodes (quote (a (b c) (d (e f)))))
