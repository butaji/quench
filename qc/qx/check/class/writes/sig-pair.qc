(define (go b) (%store (%car (wrap b)) 0 7))
(go (%alloc 1))
