(define count (let ((b (%alloc 1))) (begin (%store b 0 0) (fn () (%store b 0 (%add 1 (%load b 0)))))))
(count)
