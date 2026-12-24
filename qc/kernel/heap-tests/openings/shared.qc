(define (churn n) (if (%eq n 0) 0 (begin (fill-block 4097 0) (churn (%sub n 1)))))
(define (wref w i) (%peek (%add (%addr w) (%shl (%add i 1) 3))))
(define (reg n) (if (%eq n 0) 0 (begin (heap-finalize! (%cons n n)) (reg (%sub n 1)))))
