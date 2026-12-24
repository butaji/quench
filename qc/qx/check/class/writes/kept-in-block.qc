(define START (fill-block 1 0))
(define (make) (make-block START))
(define (note b v) (%store (%load b 0) 0 v))
(note (make) 3)
