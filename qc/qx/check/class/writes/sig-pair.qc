(sig wrap (-> ((block int)) (pair (block int) int)))
(define (wrap b) (%cons b 1))
(define (go b) (%store (%car (wrap b)) 0 7))
(go (%alloc 1))
