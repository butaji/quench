(define (even n) (if (%eq n 0) 1 (odd (%sub n 1))))
(define (odd n) (if (%eq n 0) 0 (even (%sub n 1))))
(even 20001)
