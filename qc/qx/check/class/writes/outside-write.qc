(define total 0)
(define (add! n) (set! total (%add total n)))
(define (sum xs) (if (%null? xs) total (begin (add! (%car xs)) (sum (%cdr xs)))))
(sum (quote (1 2 3)))
