(define (main n) (let ((b (%alloc 2))) (begin (%store b 0 n) (%store b 1 n) (%load b 2))))
(main 1)
