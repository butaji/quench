(define (boxed b) (%cons b 0))
(define (unwrap p) (%car p))
(define (note b v) (%store (unwrap (boxed b)) 0 v))
(note (%alloc 1) 5)
