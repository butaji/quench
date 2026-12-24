(define (zero n) (if (%eq n 0) 0 (one (%sub n 1))))
(define (one n) (if (%eq n 0) 1 (two (%sub n 1))))
(define (two n) (if (%eq n 0) 2 (zero (%sub n 1))))
(zero 10000)
