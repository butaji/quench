(define (go b) (let ((t (%alloc 1))) (begin (%store t 0 fill1) ((%load t 0) b 5))))
(go (%alloc 1))
