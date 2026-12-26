(define START (%alloc 1))
(define (make) (let ((b (%alloc 1))) (begin (%store b 0 START) b)))
(define (note b) (%store (%load b 0) 0 3))
(note (make))
