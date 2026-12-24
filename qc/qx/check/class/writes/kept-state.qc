(define count (let ((b (fill-block 1 0))) (fn () (%store b 0 (%add 1 (%load b 0))))))
(count)
