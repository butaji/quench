(define (sum o i s) (if (%lt i 100000) (sum o (%add i 1) (%add s (%load o 1))) s))
(let ((o (%alloc 2))) (begin (%store o 0 1) (%store o 1 2) (sum o 0 0)))
