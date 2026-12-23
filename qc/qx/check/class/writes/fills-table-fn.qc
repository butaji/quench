(fills fill1 b)
(define (fill1 b v) (begin (%store b 0 v) b))
(define (go b) (let ((t (%alloc 1))) (begin (%store t 0 fill1) ((%load t 0) b 5))))
(go (%alloc 1))
