(define (with f b v) (f b v))
(define (filled v) (let ((b (%alloc 1))) (begin (with (fn (c x) (%store c 0 x)) b v) (%load b 0))))
(filled 3)
