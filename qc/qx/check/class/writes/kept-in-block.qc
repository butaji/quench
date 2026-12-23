(define START (%alloc 1))
(define (make) (let ((b (%alloc 1))) (begin (%store b 0 START) b)))
(define (note b v) (%store (%load b 0) 0 v))
(note (make) 3)
