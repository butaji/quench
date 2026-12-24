(after openings/writes-with.qc)
(define (filled v) (let ((b (fill-block 1 0))) (begin (with (fn (c x) (%store c 0 x)) b v) (%load b 0))))
(filled 3)
