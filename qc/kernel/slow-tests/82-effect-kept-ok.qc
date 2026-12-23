(define (f n) (let ((b (%alloc 1))) (let ((_ (%store b 0 n))) (%load b 0))))
(f 1)
