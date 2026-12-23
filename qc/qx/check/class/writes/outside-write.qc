(define total (%alloc 1))
(define (add! n) (%store total 0 (%add (%load total 0) n)))
(define (sum xs) (if (%null? xs) (%load total 0) (begin (add! (%car xs)) (sum (%cdr xs)))))
(sum (quote (1 2 3)))
