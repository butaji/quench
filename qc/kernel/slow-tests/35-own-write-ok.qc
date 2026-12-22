(define (put! b x) (%store b 0 (%add (%load b 0) x)))
(define (put-all! b xs) (if (%null? xs) (%load b 0) (begin (put! b (%car xs)) (put-all! b (%cdr xs)))))
(define (sum xs) (let ((b (%alloc 1))) (begin (%store b 0 0) (put-all! b xs))))
(sum (quote (1 2 3)))
